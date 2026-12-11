use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::app::{
    MAX_INPUT_BYTES, compile_value, mental_model_catalog, outcome_schema, validate_value,
};
use crate::draft::{DraftResponse, draft};
use crate::json::{JsonValue, parse};
use crate::outcome::CompilationOutcome;
use crate::provider::{CommandProvider, ContractProvider, ProviderClientError};
use crate::provider_protocol::ProviderRequest;

pub(crate) const PROTOCOL_VERSION: &str = "2025-11-25";
const SERVER_NAME: &str = "prompt-contract";
const DRAFT_TOOL: &str = "draft_development_contract";
const COMPILE_TOOL: &str = "compile_development_contract";
const VALIDATE_TOOL: &str = "validate_development_contract";
const LIST_MODELS_TOOL: &str = "list_mental_models";
const MAX_REQUESTS_PER_SECOND: u32 = 64;
const MAX_PENDING_PROVIDER_CALLS: usize = 8;

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
const RATE_LIMITED: i64 = -32000;
const SERVER_BUSY: i64 = -32001;

pub(crate) fn run(provider: CommandProvider) -> io::Result<()> {
    let stdout = io::stdout();
    let mut writer = stdout.lock();
    let mut limiter = RateLimiter::new();
    let mut session = SessionState::default();
    let (events_tx, events_rx) = mpsc::sync_channel(MAX_PENDING_PROVIDER_CALLS * 4);
    let reader_events = events_tx.clone();
    thread::spawn(move || {
        let stdin = io::stdin();
        let mut reader = stdin.lock();
        let mut frame = Vec::new();
        loop {
            let event = match read_frame(&mut reader, &mut frame) {
                Ok(FrameRead::Eof) => StdioEvent::Eof,
                Ok(FrameRead::TooLarge) => StdioEvent::TooLarge,
                Ok(FrameRead::Data) => StdioEvent::Data(frame.clone()),
                Err(error) => StdioEvent::ReadError(error),
            };
            let is_eof = matches!(event, StdioEvent::Eof | StdioEvent::ReadError(_));
            if reader_events.send(event).is_err() || is_eof {
                break;
            }
        }
    });
    let mut pending_providers = 0_usize;
    let mut input_closed = false;
    let mut provider_workers = Vec::new();

    loop {
        let event = match events_rx.recv_timeout(Duration::from_millis(25)) {
            Ok(event) => event,
            Err(RecvTimeoutError::Timeout) => {
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        match event {
            StdioEvent::Eof => {
                input_closed = true;
            }
            StdioEvent::ReadError(error) => {
                shutdown_provider_workers(&provider, &mut provider_workers);
                return Err(error);
            }
            StdioEvent::ProviderResponse(response) => {
                pending_providers = pending_providers.saturating_sub(1);
                reap_finished_workers(&mut provider_workers);
                if let Some(response) = response
                    && let Err(error) = write_message(&mut writer, &response)
                {
                    shutdown_provider_workers(&provider, &mut provider_workers);
                    return Err(error);
                }
            }
            StdioEvent::TooLarge => {
                let response = if limiter.allow() {
                    error_response(
                        None,
                        PARSE_ERROR,
                        "Parse error",
                        Some(JsonValue::object([(
                            "detail",
                            JsonValue::from(format!(
                                "MCP frame exceeds the {MAX_INPUT_BYTES}-byte limit"
                            )),
                        )])),
                    )
                } else {
                    rate_limited_response(None)
                };
                if let Err(error) = write_message(&mut writer, &response) {
                    shutdown_provider_workers(&provider, &mut provider_workers);
                    return Err(error);
                }
            }
            StdioEvent::Data(frame) => {
                let response = match std::str::from_utf8(&frame) {
                    Ok(line) => dispatch_line(
                        line,
                        &mut limiter,
                        &mut session,
                        &provider,
                        &events_tx,
                        &mut pending_providers,
                        &mut provider_workers,
                    ),
                    Err(error) => Some(if limiter.allow() {
                        error_response(
                            None,
                            PARSE_ERROR,
                            "Parse error",
                            Some(JsonValue::object([(
                                "detail",
                                JsonValue::from(format!("MCP frame is not UTF-8: {error}")),
                            )])),
                        )
                    } else {
                        rate_limited_response(None)
                    }),
                };
                if let Some(response) = response
                    && let Err(error) = write_message(&mut writer, &response)
                {
                    shutdown_provider_workers(&provider, &mut provider_workers);
                    return Err(error);
                }
            }
        }
        if input_closed && pending_providers == 0 {
            break;
        }
    }
    reap_finished_workers(&mut provider_workers);
    shutdown_provider_workers(&provider, &mut provider_workers);
    Ok(())
}

enum StdioEvent {
    Data(Vec<u8>),
    TooLarge,
    ProviderResponse(Option<JsonValue>),
    Eof,
    ReadError(io::Error),
}

fn dispatch_line(
    line: &str,
    limiter: &mut RateLimiter,
    session: &mut SessionState,
    provider: &CommandProvider,
    events_tx: &mpsc::SyncSender<StdioEvent>,
    pending_providers: &mut usize,
    provider_workers: &mut Vec<thread::JoinHandle<()>>,
) -> Option<JsonValue> {
    let value = match parse(line) {
        Ok(value) => value,
        Err(error) => {
            if !limiter.allow() {
                return Some(rate_limited_response(None));
            }
            return Some(error_response(
                None,
                PARSE_ERROR,
                "Parse error",
                Some(JsonValue::object([
                    ("line", JsonValue::from(error.line as u64)),
                    ("column", JsonValue::from(error.column as u64)),
                    ("detail", JsonValue::from(error.message)),
                ])),
            ));
        }
    };
    let id = value
        .as_object()
        .and_then(|fields| fields.get("id"))
        .cloned();
    let is_notification = value.as_object().is_some_and(|fields| {
        fields.get("jsonrpc").and_then(JsonValue::as_str) == Some("2.0")
            && fields.get("method").and_then(JsonValue::as_str).is_some()
            && !fields.contains_key("id")
    });
    if !limiter.allow() {
        return if is_notification {
            None
        } else {
            Some(rate_limited_response(valid_error_id(id)))
        };
    }

    if is_long_running_draft(&value) {
        id.as_ref()?;
        if *pending_providers >= MAX_PENDING_PROVIDER_CALLS {
            return Some(server_busy_response(valid_error_id(id)));
        }
        let provider = provider.clone();
        let mut worker_session = *session;
        let response_tx = events_tx.clone();
        *pending_providers += 1;
        let worker = thread::spawn(move || {
            let response =
                handle_message_with_provider(value, Some(&provider), &mut worker_session);
            let mut event = StdioEvent::ProviderResponse(response);
            loop {
                match response_tx.try_send(event) {
                    Ok(()) => break,
                    Err(mpsc::TrySendError::Full(returned)) => {
                        if provider.is_cancelled() {
                            break;
                        }
                        event = returned;
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => break,
                }
            }
        });
        provider_workers.push(worker);
        None
    } else {
        handle_message_with_provider(value, Some(provider), session)
    }
}

fn reap_finished_workers(workers: &mut Vec<thread::JoinHandle<()>>) {
    let mut index = 0;
    while index < workers.len() {
        if workers[index].is_finished() {
            let worker = workers.swap_remove(index);
            let _ = worker.join();
        } else {
            index += 1;
        }
    }
}

fn shutdown_provider_workers(
    provider: &CommandProvider,
    workers: &mut Vec<thread::JoinHandle<()>>,
) {
    if workers.is_empty() {
        return;
    }
    provider.cancel();
    while let Some(worker) = workers.pop() {
        let _ = worker.join();
    }
}

fn is_long_running_draft(value: &JsonValue) -> bool {
    let Some(fields) = value.as_object() else {
        return false;
    };
    if fields.get("method").and_then(JsonValue::as_str) != Some("tools/call") {
        return false;
    }
    fields
        .get("params")
        .and_then(JsonValue::as_object)
        .and_then(|params| params.get("name"))
        .and_then(JsonValue::as_str)
        == Some(DRAFT_TOOL)
}

fn write_message(writer: &mut impl Write, value: &JsonValue) -> io::Result<()> {
    writer.write_all(value.to_compact_string().as_bytes())?;
    writer.write_all(b"\n")?;
    writer.flush()
}

#[cfg(test)]
fn handle_line(line: &str, limiter: &mut RateLimiter) -> Option<JsonValue> {
    let mut session = SessionState::default();
    handle_line_with_provider(line, limiter, None, &mut session)
}

#[cfg(test)]
fn handle_line_with_provider(
    line: &str,
    limiter: &mut RateLimiter,
    provider: Option<&dyn ContractProvider>,
    session: &mut SessionState,
) -> Option<JsonValue> {
    let value = match parse(line) {
        Ok(value) => value,
        Err(error) => {
            if !limiter.allow() {
                return Some(rate_limited_response(None));
            }
            return Some(error_response(
                None,
                PARSE_ERROR,
                "Parse error",
                Some(JsonValue::object([
                    ("line", JsonValue::from(error.line as u64)),
                    ("column", JsonValue::from(error.column as u64)),
                    ("detail", JsonValue::from(error.message)),
                ])),
            ));
        }
    };

    let id = value
        .as_object()
        .and_then(|fields| fields.get("id"))
        .cloned();
    let is_notification = value.as_object().is_some_and(|fields| {
        fields.get("jsonrpc").and_then(JsonValue::as_str) == Some("2.0")
            && fields.get("method").and_then(JsonValue::as_str).is_some()
            && !fields.contains_key("id")
    });
    if !limiter.allow() {
        return if is_notification {
            None
        } else {
            Some(rate_limited_response(valid_error_id(id)))
        };
    }

    handle_message_with_provider(value, provider, session)
}

fn rate_limited_response(id: Option<JsonValue>) -> JsonValue {
    error_response(
        id,
        RATE_LIMITED,
        "Rate limit exceeded",
        Some(JsonValue::object([(
            "retryAfterMs",
            JsonValue::from(1_000_u64),
        )])),
    )
}

fn server_busy_response(id: Option<JsonValue>) -> JsonValue {
    error_response(
        id,
        SERVER_BUSY,
        "Server busy",
        Some(JsonValue::object([(
            "retryAfterMs",
            JsonValue::from(1_000_u64),
        )])),
    )
}

#[cfg(test)]
fn handle_message(value: JsonValue) -> Option<JsonValue> {
    let mut session = SessionState::ready();
    handle_message_with_provider(value, None, &mut session)
}

#[cfg(test)]
fn handle_initialize_message(value: JsonValue) -> Option<JsonValue> {
    let mut session = SessionState::default();
    handle_message_with_provider(value, None, &mut session)
}

fn handle_message_with_provider(
    value: JsonValue,
    provider: Option<&dyn ContractProvider>,
    session: &mut SessionState,
) -> Option<JsonValue> {
    let fields = match value {
        JsonValue::Object(fields) => fields,
        _ => {
            return Some(error_response(
                None,
                INVALID_REQUEST,
                "Invalid Request",
                Some(JsonValue::from("MCP messages must be JSON objects")),
            ));
        }
    };

    let id = fields.get("id").cloned();
    if fields.get("jsonrpc").and_then(JsonValue::as_str) != Some("2.0") {
        return Some(error_response(
            valid_error_id(id),
            INVALID_REQUEST,
            "Invalid Request",
            Some(JsonValue::from("jsonrpc must equal \"2.0\"")),
        ));
    }

    let Some(method) = fields.get("method").and_then(JsonValue::as_str) else {
        return Some(error_response(
            valid_error_id(id),
            INVALID_REQUEST,
            "Invalid Request",
            Some(JsonValue::from("method must be a string")),
        ));
    };

    if method == "notifications/initialized" {
        if let Some(id) = id {
            return Some(error_response(
                valid_error_id(Some(id)),
                INVALID_REQUEST,
                "Invalid Request",
                Some(JsonValue::from(
                    "notifications/initialized must not include an id",
                )),
            ));
        }
        let params = match fields.get("params") {
            Some(JsonValue::Object(params)) => params,
            None => {
                if session.phase == SessionPhase::AwaitingInitialized {
                    session.phase = SessionPhase::Ready;
                }
                return None;
            }
            Some(_) => return None,
        };
        if reject_unknown_params(params, &[]).is_err() {
            return None;
        }
        if session.phase == SessionPhase::AwaitingInitialized {
            session.phase = SessionPhase::Ready;
        }
        return None;
    }

    let id = id?;
    if !is_valid_request_id(&id) {
        return Some(error_response(
            None,
            INVALID_REQUEST,
            "Invalid Request",
            Some(JsonValue::from("request id must be a string or number")),
        ));
    }

    let empty_params = JsonValue::Object(BTreeMap::new());
    let params = match fields.get("params") {
        Some(JsonValue::Object(params)) => params,
        None => empty_params.as_object().expect("empty object is an object"),
        _ => {
            return Some(error_response(
                Some(id),
                INVALID_PARAMS,
                "Invalid params",
                Some(JsonValue::from("params must be an object")),
            ));
        }
    };

    if method == "ping" {
        if let Err(error) = reject_unknown_params(params, &[]) {
            return Some(error_response(
                Some(id),
                error.code,
                error.message,
                error.data,
            ));
        }
        return Some(success_response(id, JsonValue::Object(BTreeMap::new())));
    }

    if method == "initialize" {
        let result = initialize(params, session);
        return Some(match result {
            Ok(result) => success_response(id, result),
            Err(error) => error_response(Some(id), error.code, error.message, error.data),
        });
    }

    if session.phase != SessionPhase::Ready {
        return Some(error_response(
            Some(id),
            INVALID_REQUEST,
            "Invalid Request",
            Some(JsonValue::from(
                "initialize must complete before other requests",
            )),
        ));
    }

    let result = match method {
        "tools/list" => list_tools(params),
        "tools/call" => call_tool(params, provider),
        _ => Err(ProtocolError::new(
            METHOD_NOT_FOUND,
            "Method not found",
            Some(JsonValue::object([("method", JsonValue::from(method))])),
        )),
    };

    Some(match result {
        Ok(result) => success_response(id, result),
        Err(error) => error_response(Some(id), error.code, error.message, error.data),
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SessionPhase {
    #[default]
    AwaitingInitialize,
    AwaitingInitialized,
    Ready,
}

#[derive(Clone, Copy, Debug, Default)]
struct SessionState {
    phase: SessionPhase,
}

impl SessionState {
    #[cfg(test)]
    fn ready() -> Self {
        Self {
            phase: SessionPhase::Ready,
        }
    }
}

fn initialize(
    params: &BTreeMap<String, JsonValue>,
    session: &mut SessionState,
) -> Result<JsonValue, ProtocolError> {
    if session.phase != SessionPhase::AwaitingInitialize {
        return Err(ProtocolError::new(
            INVALID_REQUEST,
            "Invalid Request",
            Some(JsonValue::from("initialize may only be called once")),
        ));
    }
    reject_unknown_params(params, &["protocolVersion", "capabilities", "clientInfo"])?;
    let Some(protocol_version) = params.get("protocolVersion").and_then(JsonValue::as_str) else {
        return Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::from("params.protocolVersion must be a string")),
        ));
    };
    if !matches!(params.get("capabilities"), Some(JsonValue::Object(_))) {
        return Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::from("params.capabilities must be an object")),
        ));
    }
    let Some(client_info) = params.get("clientInfo") else {
        return Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::from("params.clientInfo must be an object")),
        ));
    };
    validate_implementation(client_info, "clientInfo")?;
    session.phase = SessionPhase::AwaitingInitialized;
    Ok(JsonValue::object([
        (
            "protocolVersion",
            JsonValue::from(if protocol_version == PROTOCOL_VERSION {
                protocol_version
            } else {
                PROTOCOL_VERSION
            }),
        ),
        (
            "capabilities",
            JsonValue::object([(
                "tools",
                JsonValue::object([("listChanged", JsonValue::from(false))]),
            )]),
        ),
        (
            "serverInfo",
            JsonValue::object([
                ("name", JsonValue::from(SERVER_NAME)),
                ("version", JsonValue::from(env!("CARGO_PKG_VERSION"))),
            ]),
        ),
        (
            "instructions",
            JsonValue::from(
                "Use draft_development_contract for natural-language requests, or compile_development_contract and validate_development_contract for complete contracts.",
            ),
        ),
    ]))
}

fn valid_error_id(value: Option<JsonValue>) -> Option<JsonValue> {
    value.filter(is_valid_request_id)
}

fn is_valid_request_id(value: &JsonValue) -> bool {
    matches!(value, JsonValue::String(_) | JsonValue::Number(_))
}

fn validate_implementation(value: &JsonValue, name: &str) -> Result<(), ProtocolError> {
    let Some(fields) = value.as_object() else {
        return Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::from(format!("params.{name} must be an object"))),
        ));
    };
    for key in ["name", "version"] {
        if fields.get(key).and_then(JsonValue::as_str).is_none() {
            return Err(ProtocolError::new(
                INVALID_PARAMS,
                "Invalid params",
                Some(JsonValue::from(format!(
                    "params.{name}.{key} must be a string"
                ))),
            ));
        }
    }
    Ok(())
}

fn list_tools(params: &BTreeMap<String, JsonValue>) -> Result<JsonValue, ProtocolError> {
    reject_unknown_params(params, &["cursor"])?;
    if !matches!(params.get("cursor"), None | Some(JsonValue::Null)) {
        return Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::from(
                "this fixed tool list does not use pagination",
            )),
        ));
    }

    let input_schema = crate::app::compilation_schema();
    let output_schema = outcome_schema();
    Ok(JsonValue::object([(
        "tools",
        JsonValue::array([
            JsonValue::object([
                ("name", JsonValue::from(DRAFT_TOOL)),
                ("title", JsonValue::from("Draft Development Contract")),
                (
                    "description",
                    JsonValue::from(
                        "Use {\"request\":\"...\"} for one natural-language request, or a full ProviderRequest for a bounded conversation. Ask at most one material clarification question, or return a contract revalidated and compiled by the canonical core.",
                    ),
                ),
                ("inputSchema", provider_request_schema()),
                ("outputSchema", draft_response_schema()),
                ("annotations", tool_annotations()),
            ]),
            JsonValue::object([
                ("name", JsonValue::from(COMPILE_TOOL)),
                ("title", JsonValue::from("Compile Development Contract")),
                (
                    "description",
                    JsonValue::from(
                        "Validate a complete development execution contract and deterministically compile it into a Markdown prompt. Does not call the provider or infer omitted facts.",
                    ),
                ),
                ("inputSchema", input_schema.clone()),
                ("outputSchema", output_schema.clone()),
                ("annotations", tool_annotations()),
            ]),
            JsonValue::object([
                ("name", JsonValue::from(VALIDATE_TOOL)),
                ("title", JsonValue::from("Validate Development Contract")),
                (
                    "description",
                    JsonValue::from(
                        "Validate a complete development execution contract and return structured diagnostics without emitting the compiled prompt.",
                    ),
                ),
                ("inputSchema", input_schema),
                ("outputSchema", output_schema),
                ("annotations", tool_annotations()),
            ]),
            JsonValue::object([
                ("name", JsonValue::from(LIST_MODELS_TOOL)),
                ("title", JsonValue::from("List Mental Models")),
                (
                    "description",
                    JsonValue::from(
                        "Return the bounded mental-model registry, default evidence lenses, source links, and deterministic recommendation metadata.",
                    ),
                ),
                ("inputSchema", empty_object_schema()),
                ("outputSchema", mental_model_catalog_schema()),
                ("annotations", tool_annotations()),
            ]),
        ]),
    )]))
}

fn call_tool(
    params: &BTreeMap<String, JsonValue>,
    provider: Option<&dyn ContractProvider>,
) -> Result<JsonValue, ProtocolError> {
    reject_unknown_params(params, &["name", "arguments"])?;
    let Some(name) = params.get("name").and_then(JsonValue::as_str) else {
        return Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::from("params.name must be a string")),
        ));
    };
    let empty_arguments = JsonValue::Object(BTreeMap::new());
    let arguments = params.get("arguments").unwrap_or(&empty_arguments);
    if !matches!(arguments, JsonValue::Object(_)) {
        return Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::from("params.arguments must be an object")),
        ));
    }

    match name {
        DRAFT_TOOL => Ok(provider_tool_result(provider, arguments)),
        COMPILE_TOOL => Ok(tool_result(&compile_value(arguments.clone()))),
        VALIDATE_TOOL => Ok(tool_result(&validate_value(arguments.clone()))),
        LIST_MODELS_TOOL => {
            if arguments.as_object().is_some_and(|value| !value.is_empty()) {
                return Err(ProtocolError::new(
                    INVALID_PARAMS,
                    "Invalid params",
                    Some(JsonValue::from(
                        "list_mental_models accepts an empty arguments object",
                    )),
                ));
            }
            Ok(catalog_tool_result())
        }
        _ => Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::object([("unknownTool", JsonValue::from(name))])),
        )),
    }
}

fn provider_tool_result(
    provider: Option<&dyn ContractProvider>,
    arguments: &JsonValue,
) -> JsonValue {
    let Some(provider) = provider else {
        return provider_error_tool_result(&ProviderClientError::new(
            "PROVIDER_NOT_CONFIGURED",
            "the MCP process was started without a provider adapter",
            false,
        ));
    };
    let request = match provider_request_from_arguments(arguments) {
        Ok(request) => request,
        Err(error) => {
            return provider_error_tool_result(&ProviderClientError::new(
                "PROVIDER_REQUEST_INVALID",
                error,
                false,
            ));
        }
    };
    match draft(provider, &request) {
        Ok(response) => serde_tool_result(&response),
        Err(error) => provider_error_tool_result(&error),
    }
}

fn serde_tool_result(response: &DraftResponse) -> JsonValue {
    let encoded =
        serde_json::to_string(response).expect("DraftResponse serialization is infallible");
    let structured = parse(&encoded).expect("serialized DraftResponse must be valid JSON");
    JsonValue::object([
        (
            "content",
            JsonValue::array([JsonValue::object([
                ("type", JsonValue::from("text")),
                ("text", JsonValue::from(response_text(response))),
            ])]),
        ),
        ("structuredContent", structured),
        ("isError", JsonValue::from(false)),
    ])
}

fn response_text(response: &DraftResponse) -> String {
    match response {
        DraftResponse::Question { question, .. } => question.clone(),
        DraftResponse::Compiled { prompt, .. } => prompt.clone(),
    }
}

fn provider_error_tool_result(error: &ProviderClientError) -> JsonValue {
    let encoded = serde_json::to_string(&error.to_json()).expect("provider error serialization");
    let structured = parse(&encoded).expect("serialized provider error must be valid JSON");
    JsonValue::object([
        (
            "content",
            JsonValue::array([JsonValue::object([
                ("type", JsonValue::from("text")),
                (
                    "text",
                    JsonValue::from(format!("{}: {}", error.code, error.message)),
                ),
            ])]),
        ),
        ("structuredContent", structured),
        ("isError", JsonValue::from(true)),
    ])
}

fn provider_request_schema() -> JsonValue {
    let full_request = parse(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/schemas/provider-request.schema.json"
    )))
    .expect("provider request schema");
    JsonValue::object([
        ("title", JsonValue::from("Draft Development Contract input")),
        ("type", JsonValue::from("object")),
        (
            "description",
            JsonValue::from(
                "Use the simple request form for one natural-language question, or the full ProviderRequest for an existing conversation.",
            ),
        ),
        (
            "oneOf",
            JsonValue::array([simple_request_schema(), full_request]),
        ),
    ])
}

fn simple_request_schema() -> JsonValue {
    parse(include_str!("../schemas/simple-request.schema.json")).expect("simple request schema")
}

fn provider_request_from_arguments(arguments: &JsonValue) -> Result<ProviderRequest, String> {
    if arguments
        .as_object()
        .is_some_and(|fields| fields.contains_key("request"))
    {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Simple {
            request: String,
            #[serde(default)]
            prompt_options: crate::prompt_profile::PromptOptions,
        }
        let input: Simple = serde_json::from_str(&arguments.to_compact_string())
            .map_err(|error| format!("invalid simple request: {error}"))?;
        let mut request = ProviderRequest::from_simple_request(&input.request)?;
        request.settings.prompt_options = input.prompt_options;
        return Ok(request);
    }
    let request: ProviderRequest = serde_json::from_str(&arguments.to_compact_string())
        .map_err(|error| format!("provider request JSON is invalid: {error}"))?;
    request.validate()?;
    Ok(request)
}

fn draft_response_schema() -> JsonValue {
    parse(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/schemas/draft-response.schema.json"
    )))
    .expect("draft response schema")
}

fn catalog_tool_result() -> JsonValue {
    let catalog = mental_model_catalog();
    JsonValue::object([
        (
            "content",
            JsonValue::array([JsonValue::object([
                ("type", JsonValue::from("text")),
                ("text", JsonValue::from(catalog.to_pretty_string())),
            ])]),
        ),
        ("structuredContent", catalog),
        ("isError", JsonValue::from(false)),
    ])
}

fn tool_result(outcome: &CompilationOutcome) -> JsonValue {
    let structured = outcome.to_json();
    let mut text = outcome.to_text();
    if text.trim().is_empty() {
        text.push_str("VALID\n");
    }
    JsonValue::object([
        (
            "content",
            JsonValue::array([JsonValue::object([
                ("type", JsonValue::from("text")),
                ("text", JsonValue::from(text)),
            ])]),
        ),
        ("structuredContent", structured),
        ("isError", JsonValue::from(!outcome.is_valid())),
    ])
}

fn empty_object_schema() -> JsonValue {
    JsonValue::object([
        ("type", JsonValue::from("object")),
        ("additionalProperties", JsonValue::from(false)),
    ])
}

fn mental_model_catalog_schema() -> JsonValue {
    // The advertised output schema must describe the registry this process
    // actually serves, so both bounds are read from the registry itself.
    let registry_size = crate::mental_models::registry_size() as u64;
    let maximum_selected = crate::mental_models::MAX_SELECTED as u64;
    let string_schema = || JsonValue::object([("type", JsonValue::from("string"))]);
    let string_array_schema = || {
        JsonValue::object([
            ("type", JsonValue::from("array")),
            ("items", string_schema()),
        ])
    };
    let model_schema = JsonValue::object([
        ("type", JsonValue::from("object")),
        ("additionalProperties", JsonValue::from(false)),
        (
            "required",
            JsonValue::strings([
                "default_lens",
                "governs",
                "id",
                "keywords",
                "name",
                "principle",
                "recommended_gates",
                "recommended_modes",
                "source",
                "source_url",
            ]),
        ),
        (
            "properties",
            JsonValue::object([
                ("default_lens", string_schema()),
                ("governs", string_schema()),
                ("id", string_schema()),
                ("keywords", string_array_schema()),
                ("name", string_schema()),
                ("principle", string_schema()),
                ("recommended_gates", string_array_schema()),
                ("recommended_modes", string_array_schema()),
                ("source", string_schema()),
                ("source_url", string_schema()),
            ]),
        ),
    ]);
    JsonValue::object([
        ("type", JsonValue::from("object")),
        ("additionalProperties", JsonValue::from(false)),
        (
            "required",
            JsonValue::strings(["format", "models", "maximum_selected"]),
        ),
        (
            "properties",
            JsonValue::object([
                ("format", string_schema()),
                (
                    "models",
                    JsonValue::object([
                        ("type", JsonValue::from("array")),
                        ("minItems", JsonValue::from(registry_size)),
                        ("maxItems", JsonValue::from(registry_size)),
                        ("items", model_schema),
                    ]),
                ),
                (
                    "maximum_selected",
                    JsonValue::object([
                        ("type", JsonValue::from("integer")),
                        ("minimum", JsonValue::from(maximum_selected)),
                        ("maximum", JsonValue::from(maximum_selected)),
                    ]),
                ),
            ]),
        ),
    ])
}

fn tool_annotations() -> JsonValue {
    JsonValue::object([
        ("readOnlyHint", JsonValue::from(true)),
        ("destructiveHint", JsonValue::from(false)),
        ("idempotentHint", JsonValue::from(true)),
        ("openWorldHint", JsonValue::from(false)),
    ])
}

fn reject_unknown_params(
    params: &BTreeMap<String, JsonValue>,
    allowed: &[&str],
) -> Result<(), ProtocolError> {
    if let Some(meta) = params.get("_meta")
        && !matches!(meta, JsonValue::Object(_))
    {
        return Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::from("params._meta must be an object")),
        ));
    }
    if let Some(key) = params
        .keys()
        .find(|key| key.as_str() != "_meta" && !allowed.contains(&key.as_str()))
    {
        Err(ProtocolError::new(
            INVALID_PARAMS,
            "Invalid params",
            Some(JsonValue::object([(
                "unknownParameter",
                JsonValue::from(key.clone()),
            )])),
        ))
    } else {
        Ok(())
    }
}

fn success_response(id: JsonValue, result: JsonValue) -> JsonValue {
    JsonValue::object([
        ("jsonrpc", JsonValue::from("2.0")),
        ("id", id),
        ("result", result),
    ])
}

fn error_response(
    id: Option<JsonValue>,
    code: i64,
    message: &str,
    data: Option<JsonValue>,
) -> JsonValue {
    let mut error_fields = vec![
        ("code", JsonValue::from(code)),
        ("message", JsonValue::from(message)),
    ];
    if let Some(data) = data {
        error_fields.push(("data", data));
    }

    JsonValue::object([
        ("jsonrpc", JsonValue::from("2.0")),
        ("id", id.unwrap_or(JsonValue::Null)),
        ("error", JsonValue::object(error_fields)),
    ])
}

#[derive(Debug)]
struct ProtocolError {
    code: i64,
    message: &'static str,
    data: Option<JsonValue>,
}

impl ProtocolError {
    fn new(code: i64, message: &'static str, data: Option<JsonValue>) -> Self {
        Self {
            code,
            message,
            data,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameRead {
    Eof,
    Data,
    TooLarge,
}

fn read_frame(reader: &mut impl BufRead, frame: &mut Vec<u8>) -> io::Result<FrameRead> {
    frame.clear();
    let mut too_large = false;

    loop {
        let buffer = reader.fill_buf()?;
        if buffer.is_empty() {
            return Ok(if too_large {
                FrameRead::TooLarge
            } else if frame.is_empty() {
                FrameRead::Eof
            } else {
                strip_carriage_return(frame);
                FrameRead::Data
            });
        }

        let newline = buffer.iter().position(|byte| *byte == b'\n');
        let chunk_len = newline.unwrap_or(buffer.len());
        if !too_large {
            if frame.len().saturating_add(chunk_len) <= MAX_INPUT_BYTES {
                frame.extend_from_slice(&buffer[..chunk_len]);
            } else {
                too_large = true;
                frame.clear();
            }
        }

        let consumed = chunk_len + usize::from(newline.is_some());
        reader.consume(consumed);
        if newline.is_some() {
            if too_large {
                return Ok(FrameRead::TooLarge);
            }
            strip_carriage_return(frame);
            return Ok(FrameRead::Data);
        }
    }
}

fn strip_carriage_return(frame: &mut Vec<u8>) {
    if frame.last() == Some(&b'\r') {
        frame.pop();
    }
}

#[derive(Debug)]
struct RateLimiter {
    window_started: Instant,
    requests: u32,
}

impl RateLimiter {
    fn new() -> Self {
        Self {
            window_started: Instant::now(),
            requests: 0,
        }
    }

    fn allow(&mut self) -> bool {
        if self.window_started.elapsed() >= Duration::from_secs(1) {
            self.window_started = Instant::now();
            self.requests = 0;
        }
        if self.requests >= MAX_REQUESTS_PER_SECOND {
            return false;
        }
        self.requests += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::example_value;
    use std::io::Cursor;

    fn array(value: &JsonValue) -> Option<&[JsonValue]> {
        match value {
            JsonValue::Array(values) => Some(values),
            _ => None,
        }
    }

    fn request(method: &str, params: JsonValue) -> JsonValue {
        JsonValue::object([
            ("jsonrpc", JsonValue::from("2.0")),
            ("id", JsonValue::from(1_i64)),
            ("method", JsonValue::from(method)),
            ("params", params),
        ])
    }

    #[test]
    fn initialize_negotiates_standard_protocol() {
        let response = handle_initialize_message(request(
            "initialize",
            JsonValue::object([
                ("protocolVersion", JsonValue::from(PROTOCOL_VERSION)),
                ("capabilities", JsonValue::empty_object()),
                (
                    "clientInfo",
                    JsonValue::object([
                        ("name", JsonValue::from("test-client")),
                        ("version", JsonValue::from("1.0.0")),
                    ]),
                ),
            ]),
        ))
        .expect("response");
        let result = response
            .as_object()
            .and_then(|root| root.get("result"))
            .and_then(JsonValue::as_object)
            .expect("result");
        assert_eq!(
            result.get("protocolVersion").and_then(JsonValue::as_str),
            Some(PROTOCOL_VERSION)
        );
        assert!(result.get("capabilities").is_some());
        assert!(result.get("serverInfo").is_some());
    }

    #[test]
    fn initialized_notification_opens_standard_request_session() {
        let mut session = SessionState::default();
        let initialize = request(
            "initialize",
            JsonValue::object([
                ("protocolVersion", JsonValue::from(PROTOCOL_VERSION)),
                ("capabilities", JsonValue::empty_object()),
                (
                    "clientInfo",
                    JsonValue::object([
                        ("name", JsonValue::from("test-client")),
                        ("version", JsonValue::from("1.0.0")),
                    ]),
                ),
            ]),
        );
        assert!(handle_message_with_provider(initialize, None, &mut session).is_some());
        let initialized = JsonValue::object([
            ("jsonrpc", JsonValue::from("2.0")),
            ("method", JsonValue::from("notifications/initialized")),
        ]);
        assert!(handle_message_with_provider(initialized, None, &mut session).is_none());
        let tools = handle_message_with_provider(
            request("tools/list", JsonValue::empty_object()),
            None,
            &mut session,
        )
        .expect("tools response");
        assert!(
            tools
                .as_object()
                .is_some_and(|fields| fields.contains_key("result"))
        );
    }

    #[test]
    fn initialized_notification_before_initialize_does_not_unlock_session() {
        let mut session = SessionState::default();
        let notification = JsonValue::object([
            ("jsonrpc", JsonValue::from("2.0")),
            ("method", JsonValue::from("notifications/initialized")),
        ]);
        assert!(handle_message_with_provider(notification, None, &mut session).is_none());
        let response = handle_message_with_provider(
            request("tools/list", JsonValue::empty_object()),
            None,
            &mut session,
        )
        .expect("response");
        assert_eq!(error_code(&response), Some(INVALID_REQUEST));
    }

    #[test]
    fn reserved_meta_is_accepted_but_invalid_meta_is_rejected() {
        let response = handle_message(request(
            "tools/list",
            JsonValue::object([(
                "_meta",
                JsonValue::object([("traceId", JsonValue::from("trace-1"))]),
            )]),
        ))
        .expect("response");
        assert!(
            response
                .as_object()
                .is_some_and(|fields| fields.contains_key("result"))
        );

        let response = handle_message(request(
            "tools/list",
            JsonValue::object([("_meta", JsonValue::from("invalid"))]),
        ))
        .expect("response");
        assert_eq!(error_code(&response), Some(INVALID_PARAMS));
    }

    #[test]
    fn ping_is_available_before_initialization() {
        let mut session = SessionState::default();
        let response = handle_message_with_provider(
            request("ping", JsonValue::empty_object()),
            None,
            &mut session,
        )
        .expect("response");
        assert_eq!(
            response.as_object().and_then(|fields| fields.get("result")),
            Some(&JsonValue::empty_object())
        );
    }

    #[test]
    fn tools_list_is_fixed_and_deterministic() {
        let response =
            handle_message(request("tools/list", JsonValue::empty_object())).expect("response");
        let result = response
            .as_object()
            .and_then(|root| root.get("result"))
            .and_then(JsonValue::as_object)
            .expect("result");
        let tools = result.get("tools").and_then(array).expect("tools");
        assert_eq!(tools.len(), 4);
        assert_eq!(
            tools[0]
                .as_object()
                .and_then(|tool| tool.get("name"))
                .and_then(JsonValue::as_str),
            Some(DRAFT_TOOL)
        );
    }

    #[test]
    fn draft_tool_advertises_simple_and_full_request_shapes() {
        let response =
            handle_message(request("tools/list", JsonValue::empty_object())).expect("response");
        let tools = response
            .as_object()
            .and_then(|root| root.get("result"))
            .and_then(JsonValue::as_object)
            .and_then(|result| result.get("tools"))
            .and_then(array)
            .expect("tools");
        let schema = tools[0]
            .as_object()
            .and_then(|tool| tool.get("inputSchema"))
            .and_then(JsonValue::as_object)
            .expect("draft input schema");
        let shapes = schema.get("oneOf").and_then(array).expect("input shapes");
        assert_eq!(shapes.len(), 2);
        assert_eq!(
            shapes[0]
                .as_object()
                .and_then(|shape| shape.get("required"))
                .and_then(array)
                .and_then(|required| required.first())
                .and_then(JsonValue::as_str),
            Some("request")
        );
    }

    #[test]
    fn simple_and_full_draft_arguments_share_validated_request_shape() {
        let simple = provider_request_from_arguments(&JsonValue::object([(
            "request",
            JsonValue::from("Fix the queue recovery path"),
        )]))
        .expect("simple request");
        assert_eq!(simple.settings.workspace, ".");
        assert_eq!(
            simple.settings.permission,
            crate::provider_protocol::PermissionPreference::Auto
        );
        assert_eq!(simple.conversation.len(), 1);

        let full = parse(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/provider-request.json"
        )))
        .expect("full request JSON");
        let full = provider_request_from_arguments(&full).expect("full request");
        assert_eq!(full.request_id, "request-example-0001");
    }

    #[test]
    fn mental_model_tool_returns_the_bounded_registry() {
        let response = handle_message(request(
            "tools/call",
            JsonValue::object([
                ("name", JsonValue::from(LIST_MODELS_TOOL)),
                ("arguments", JsonValue::empty_object()),
            ]),
        ))
        .expect("response");
        let structured = response
            .as_object()
            .and_then(|root| root.get("result"))
            .and_then(JsonValue::as_object)
            .and_then(|result| result.get("structuredContent"))
            .and_then(JsonValue::as_object)
            .expect("structured registry");
        assert_eq!(
            structured.get("format").and_then(JsonValue::as_str),
            Some("prompt-contract-mental-model-registry/1")
        );
        assert_eq!(
            structured.get("maximum_selected"),
            Some(&JsonValue::from(5_u64))
        );
        assert_eq!(
            structured
                .get("models")
                .and_then(array)
                .map(|models| models.len()),
            Some(crate::mental_models::registry_size())
        );
    }

    #[test]
    fn compile_tool_returns_structured_outcome() {
        let response = handle_message(request(
            "tools/call",
            JsonValue::object([
                ("name", JsonValue::from(COMPILE_TOOL)),
                ("arguments", example_value()),
            ]),
        ))
        .expect("response");
        let result = response
            .as_object()
            .and_then(|root| root.get("result"))
            .and_then(JsonValue::as_object)
            .expect("result");
        assert_eq!(
            result.get("isError").and_then(JsonValue::as_bool),
            Some(false)
        );
        assert_eq!(
            result
                .get("structuredContent")
                .and_then(JsonValue::as_object)
                .and_then(|outcome| outcome.get("status"))
                .and_then(JsonValue::as_str),
            Some("valid")
        );
    }

    #[test]
    fn numeric_request_ids_are_echoed_without_integer_narrowing() {
        let request = JsonValue::object([
            ("jsonrpc", JsonValue::from("2.0")),
            ("id", JsonValue::Number("1.5".to_owned())),
            ("method", JsonValue::from("initialize")),
            (
                "params",
                JsonValue::object([
                    ("protocolVersion", JsonValue::from(PROTOCOL_VERSION)),
                    ("capabilities", JsonValue::empty_object()),
                    (
                        "clientInfo",
                        JsonValue::object([
                            ("name", JsonValue::from("test-client")),
                            ("version", JsonValue::from("1.0.0")),
                        ]),
                    ),
                ]),
            ),
        ]);
        let response = handle_initialize_message(request).expect("request must receive a response");
        assert_eq!(
            response.as_object().and_then(|root| root.get("id")),
            Some(&JsonValue::Number("1.5".to_owned()))
        );
    }

    #[test]
    fn requests_before_initialize_are_rejected() {
        let mut session = SessionState::default();
        let response = handle_message_with_provider(
            request("tools/list", JsonValue::empty_object()),
            None,
            &mut session,
        )
        .expect("response");
        assert_eq!(error_code(&response), Some(INVALID_REQUEST));
    }

    #[test]
    fn unsupported_version_is_negotiated_to_server_version() {
        let response = handle_initialize_message(request(
            "initialize",
            JsonValue::object([
                ("protocolVersion", JsonValue::from("1900-01-01")),
                ("capabilities", JsonValue::empty_object()),
                (
                    "clientInfo",
                    JsonValue::object([
                        ("name", JsonValue::from("test-client")),
                        ("version", JsonValue::from("1.0.0")),
                    ]),
                ),
            ]),
        ))
        .expect("response");
        assert_eq!(
            response
                .as_object()
                .and_then(|root| root.get("result"))
                .and_then(JsonValue::as_object)
                .and_then(|result| result.get("protocolVersion"))
                .and_then(JsonValue::as_str),
            Some(PROTOCOL_VERSION)
        );
    }

    #[test]
    fn unknown_tool_is_invalid_params() {
        let response = handle_message(request(
            "tools/call",
            JsonValue::object([
                ("name", JsonValue::from("unknown")),
                ("arguments", JsonValue::empty_object()),
            ]),
        ))
        .expect("response");
        assert_eq!(error_code(&response), Some(INVALID_PARAMS));
    }

    #[test]
    fn invalid_contract_is_a_tool_error_result() {
        let response = handle_message(request(
            "tools/call",
            JsonValue::object([
                ("name", JsonValue::from(COMPILE_TOOL)),
                ("arguments", JsonValue::empty_object()),
            ]),
        ))
        .expect("response");
        let result = response
            .as_object()
            .and_then(|root| root.get("result"))
            .and_then(JsonValue::as_object)
            .expect("result");
        assert_eq!(
            result.get("isError").and_then(JsonValue::as_bool),
            Some(true)
        );
    }

    #[test]
    fn continuation_fields_are_rejected_for_single_step_tools() {
        let response = handle_message(request(
            "tools/call",
            JsonValue::object([
                ("name", JsonValue::from(COMPILE_TOOL)),
                ("arguments", example_value()),
                ("requestState", JsonValue::from("state")),
            ]),
        ))
        .expect("response");
        assert_eq!(error_code(&response), Some(INVALID_PARAMS));
    }

    #[test]
    fn process_rate_limit_covers_parse_errors_invalid_requests_and_notifications() {
        let mut limiter = RateLimiter {
            window_started: Instant::now(),
            requests: MAX_REQUESTS_PER_SECOND,
        };
        let parse_error = handle_line("{", &mut limiter).expect("rate-limit response");
        assert_eq!(error_code(&parse_error), Some(RATE_LIMITED));

        let invalid_request = handle_line("[]", &mut limiter).expect("rate-limit response");
        assert_eq!(error_code(&invalid_request), Some(RATE_LIMITED));

        let notification = r#"{"jsonrpc":"2.0","method":"tools/list","params":{}}"#;
        assert_eq!(handle_line(notification, &mut limiter), None);

        let request = request("initialize", JsonValue::empty_object());
        let response =
            handle_line(&request.to_compact_string(), &mut limiter).expect("rate-limit response");
        assert_eq!(error_code(&response), Some(RATE_LIMITED));
        assert_eq!(
            response.as_object().and_then(|root| root.get("id")),
            Some(&JsonValue::from(1_i64))
        );
    }

    #[test]
    fn oversized_frame_is_drained_and_reported() {
        let mut bytes = vec![b'x'; MAX_INPUT_BYTES + 1];
        bytes.push(b'\n');
        bytes.extend_from_slice(b"{}\n");
        let mut input = Cursor::new(bytes);
        let mut frame = Vec::new();
        assert_eq!(
            read_frame(&mut input, &mut frame).expect("large frame"),
            FrameRead::TooLarge
        );
        assert_eq!(
            read_frame(&mut input, &mut frame).expect("next frame"),
            FrameRead::Data
        );
        assert_eq!(frame, b"{}");
    }

    #[test]
    fn frame_reader_bounds_and_splits_lines() {
        let mut input = Cursor::new(b"{}\n[]\r\n".to_vec());
        let mut frame = Vec::new();
        assert_eq!(
            read_frame(&mut input, &mut frame).expect("frame"),
            FrameRead::Data
        );
        assert_eq!(frame, b"{}");
        assert_eq!(
            read_frame(&mut input, &mut frame).expect("frame"),
            FrameRead::Data
        );
        assert_eq!(frame, b"[]");
        assert_eq!(
            read_frame(&mut input, &mut frame).expect("frame"),
            FrameRead::Eof
        );
    }

    fn error_code(value: &JsonValue) -> Option<i64> {
        value
            .as_object()?
            .get("error")?
            .as_object()?
            .get("code")?
            .as_i64()
    }

    #[test]
    fn simple_draft_carries_explicit_output_profile() {
        let arguments = parse(
            r#"{"request":"Analyze repository", "promptOptions": {
            "target":{"type":"previous"}, "case":"repository_analysis"}}
        "#,
        )
        .unwrap();
        let selected = provider_request_from_arguments(&arguments).unwrap();
        assert_eq!(selected.settings.prompt_options.target.model(), "gpt-4.1");
        assert!(
            provider_request_from_arguments(
                &parse(r#"{"request":"Analyze", "promptOptions":{"target":{"type":"future"}}}"#)
                    .unwrap()
            )
            .is_err()
        );
    }
}
