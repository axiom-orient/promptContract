use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::app::{
    EXAMPLE_JSON, MAX_INPUT_BYTES, compile_text, contract_schema, mental_model_catalog,
    outcome_schema, validate_text,
};
use crate::draft::{DraftResponse, draft};
#[cfg(test)]
use crate::json::JsonValue;
use crate::library::PromptStore;
use crate::provider::{CommandProvider, ContractProvider};
use crate::provider_protocol::{MAX_PROVIDER_REQUEST_BYTES, ProviderRequest};
use crate::stage_program;

const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Upper bound on connections served at once, so a slow provider turn cannot
/// block the rest of the UI and a stuck client cannot spawn threads without end.
const MAX_CONCURRENT_CONNECTIONS: usize = 8;
const INDEX_HTML: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/index.html"));
const APP_JS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/app.js"));
const APP_CSS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/app.css"));

pub(crate) fn run(bind: &str, open_browser: bool, provider: CommandProvider) -> io::Result<()> {
    let requested = bind.parse::<SocketAddr>().map_err(|error| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid bind address {bind:?}: {error}"),
        )
    })?;
    if !requested.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the UI only binds to loopback addresses",
        ));
    }

    let listener = TcpListener::bind(requested)?;
    let local = listener.local_addr()?;
    let url = format!("http://{local}/");
    eprintln!("prompt-contract UI: {url}");
    if open_browser && let Err(error) = open_url(&url) {
        eprintln!("prompt-contract UI: could not open browser: {error}");
    }

    // One provider turn can legitimately run for minutes, so connections are
    // served off the accept loop. The count is capped instead of queued: a
    // local UI should refuse work it cannot start rather than let a browser
    // wait behind someone else's provider call.
    let provider = Arc::new(provider);
    let library = Arc::new(PromptStore::from_environment()?);
    let active = Arc::new(AtomicUsize::new(0));
    for connection in listener.incoming() {
        match connection {
            Ok(mut stream) => {
                if active.load(Ordering::Acquire) >= MAX_CONCURRENT_CONNECTIONS {
                    let _ = Response::text(
                        503,
                        "Service Unavailable",
                        "too many concurrent local connections",
                    )
                    .write_to(&mut stream);
                    continue;
                }
                let permit = ConnectionPermit::acquire(&active);
                let provider = Arc::clone(&provider);
                let library = Arc::clone(&library);
                let worker = thread::Builder::new()
                    .name("prompt-contract-ui".to_owned())
                    .spawn(move || {
                        let _permit = permit;
                        if let Err(error) =
                            serve_connection(stream, local, provider.as_ref(), library.as_ref())
                        {
                            eprintln!("prompt-contract UI connection error: {error}");
                        }
                    });
                if let Err(error) = worker {
                    eprintln!("prompt-contract UI worker error: {error}");
                }
            }
            Err(error) => eprintln!("prompt-contract UI accept error: {error}"),
        }
    }
    Ok(())
}

/// Keeps the in-flight connection count accurate even when a worker unwinds.
struct ConnectionPermit(Arc<AtomicUsize>);

impl ConnectionPermit {
    fn acquire(active: &Arc<AtomicUsize>) -> Self {
        active.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(active))
    }
}

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn serve_connection(
    mut stream: TcpStream,
    local: SocketAddr,
    provider: &dyn ContractProvider,
    library: &PromptStore,
) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;

    let response = match read_request(&mut stream) {
        Ok(request) => route(&request, local, provider, library),
        Err(error) => Response::text(error.status, error.reason, &error.message),
    };
    response.write_to(&mut stream)
}

#[derive(Debug)]
struct Request {
    method: String,
    path: String,
    query: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

#[derive(Debug)]
struct RequestError {
    status: u16,
    reason: &'static str,
    message: String,
}

impl RequestError {
    fn new(status: u16, reason: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            reason,
            message: message.into(),
        }
    }
}

fn read_request(stream: &mut TcpStream) -> Result<Request, RequestError> {
    let mut buffer = Vec::with_capacity(4096);
    let header_end = loop {
        if let Some(position) = find_bytes(&buffer, b"\r\n\r\n") {
            let header_end = position + 4;
            if header_end > MAX_HEADER_BYTES {
                return Err(RequestError::new(
                    431,
                    "Request Header Fields Too Large",
                    "request headers exceed the local limit",
                ));
            }
            break header_end;
        }
        if buffer.len() >= MAX_HEADER_BYTES {
            return Err(RequestError::new(
                431,
                "Request Header Fields Too Large",
                "request headers exceed the local limit",
            ));
        }
        let mut chunk = [0_u8; 4096];
        let read = stream.read(&mut chunk).map_err(|error| {
            RequestError::new(
                400,
                "Bad Request",
                format!("could not read request: {error}"),
            )
        })?;
        if read == 0 {
            return Err(RequestError::new(
                400,
                "Bad Request",
                "connection closed before request headers completed",
            ));
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_HEADER_BYTES + MAX_INPUT_BYTES {
            return Err(RequestError::new(
                413,
                "Content Too Large",
                "request exceeds the local input limit",
            ));
        }
    };

    let head = std::str::from_utf8(&buffer[..header_end - 4]).map_err(|_| {
        RequestError::new(400, "Bad Request", "request headers must be valid UTF-8")
    })?;
    let mut lines = head.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| RequestError::new(400, "Bad Request", "missing request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| RequestError::new(400, "Bad Request", "missing HTTP method"))?;
    let target = parts
        .next()
        .ok_or_else(|| RequestError::new(400, "Bad Request", "missing request target"))?;
    let version = parts
        .next()
        .ok_or_else(|| RequestError::new(400, "Bad Request", "missing HTTP version"))?;
    if parts.next().is_some() || !matches!(version, "HTTP/1.0" | "HTTP/1.1") {
        return Err(RequestError::new(
            400,
            "Bad Request",
            "invalid request line",
        ));
    }
    if !target.starts_with('/') || target.contains('#') {
        return Err(RequestError::new(
            400,
            "Bad Request",
            "only origin-form request targets are accepted",
        ));
    }

    let mut headers = BTreeMap::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Err(RequestError::new(
                400,
                "Bad Request",
                "malformed request header",
            ));
        };
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
        {
            return Err(RequestError::new(
                400,
                "Bad Request",
                "invalid request header name",
            ));
        }
        if headers
            .insert(name.clone(), value.trim().to_owned())
            .is_some()
        {
            return Err(RequestError::new(
                400,
                "Bad Request",
                format!("duplicate request header: {name}"),
            ));
        }
    }

    if headers.contains_key("transfer-encoding") {
        return Err(RequestError::new(
            400,
            "Bad Request",
            "transfer-encoding is not supported",
        ));
    }
    let content_length = match headers.get("content-length") {
        Some(value) => value.parse::<usize>().map_err(|_| {
            RequestError::new(400, "Bad Request", "content-length must be an integer")
        })?,
        None => 0,
    };
    if content_length > MAX_INPUT_BYTES {
        return Err(RequestError::new(
            413,
            "Content Too Large",
            "request body exceeds the local input limit",
        ));
    }

    let mut body = buffer[header_end..].to_vec();
    if body.len() > content_length {
        return Err(RequestError::new(
            400,
            "Bad Request",
            "HTTP pipelining and bytes beyond content-length are not accepted",
        ));
    }
    while body.len() < content_length {
        let remaining = content_length - body.len();
        let mut chunk = [0_u8; 4096];
        let limit = remaining.min(chunk.len());
        let read = stream.read(&mut chunk[..limit]).map_err(|error| {
            RequestError::new(400, "Bad Request", format!("could not read body: {error}"))
        })?;
        if read == 0 {
            return Err(RequestError::new(
                400,
                "Bad Request",
                "connection closed before request body completed",
            ));
        }
        body.extend_from_slice(&chunk[..read]);
    }

    let (path, query) = target
        .split_once('?')
        .map_or((target, ""), |(path, query)| (path, query));
    Ok(Request {
        method: method.to_owned(),
        path: path.to_owned(),
        query: query.to_owned(),
        headers,
        body,
    })
}

fn route(
    request: &Request,
    local: SocketAddr,
    provider: &dyn ContractProvider,
    library: &PromptStore,
) -> Response {
    if !request
        .headers
        .get("host")
        .is_some_and(|host| host_allowed(host, local))
    {
        return Response::text(403, "Forbidden", "invalid Host header");
    }
    if !request
        .headers
        .get("origin")
        .is_none_or(|origin| origin_allowed(origin, local))
    {
        return Response::text(403, "Forbidden", "cross-origin requests are not allowed");
    }

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => Response::asset("text/html; charset=utf-8", INDEX_HTML),
        ("GET", "/app.js") => Response::asset("text/javascript; charset=utf-8", APP_JS),
        ("GET", "/app.css") => Response::asset("text/css; charset=utf-8", APP_CSS),
        ("GET", "/health") => Response::json(
            200,
            "OK",
            "{\"status\":\"ok\",\"provider\":\"configured\"}\n",
        ),
        ("GET", "/api/example") => Response::json(200, "OK", EXAMPLE_JSON),
        ("GET", "/api/schema") => Response::json(200, "OK", &contract_schema().to_pretty_string()),
        ("GET", "/api/outcome-schema") => {
            Response::json(200, "OK", &outcome_schema().to_pretty_string())
        }
        ("GET", "/api/profiles") => {
            Response::json(200, "OK", &crate::prompt_profile::catalog().to_string())
        }
        ("GET", "/api/models") => {
            Response::json(200, "OK", &mental_model_catalog().to_pretty_string())
        }
        ("GET", "/api/stages") => api_stages(),
        ("GET", "/api/prompts") => api_prompts(request, library),
        ("GET", path) if path.starts_with("/api/stages/") => api_stage_context(path),
        ("POST", "/api/draft") => api_draft(request, provider, library),
        ("POST", "/api/compile") => api_contract(request, true),
        ("POST", "/api/validate") => api_contract(request, false),
        ("GET", _) | ("POST", _) => Response::text(404, "Not Found", "not found"),
        _ => Response::text(405, "Method Not Allowed", "method not allowed"),
    }
}

fn api_stages() -> Response {
    match stage_program::render_stage_list_json() {
        Ok(body) => Response::json(200, "OK", &body),
        Err(error) => Response::json(
            500,
            "Internal Server Error",
            &serde_json::json!({
                "status": "error",
                "error": {
                    "code": "STAGE_PROGRAM_INVALID",
                    "message": error,
                    "retryable": false
                }
            })
            .to_string(),
        ),
    }
}

fn api_stage_context(path: &str) -> Response {
    let Some(id) = path
        .strip_prefix("/api/stages/")
        .and_then(|value| value.strip_suffix("/context"))
    else {
        return Response::text(404, "Not Found", "stage context not found");
    };
    let stage = match stage_program::find_stage(id) {
        Ok(Some(stage)) => stage,
        Ok(None) => return Response::text(404, "Not Found", "stage not found"),
        Err(error) => return Response::text(500, "Internal Server Error", &error),
    };
    let context = match stage_program::context_for(id) {
        Ok(context) => context,
        Err(error) => return Response::text(500, "Internal Server Error", &error),
    };
    Response::json(
        200,
        "OK",
        &serde_json::json!({
            "stage": stage,
            "context": context
        })
        .to_string(),
    )
}

fn api_prompts(request: &Request, library: &PromptStore) -> Response {
    let query = match query_parameter(&request.query, "query") {
        Ok(value) => value,
        Err(error) => return Response::text(400, "Bad Request", &error),
    };
    let stage = match query_parameter(&request.query, "stage") {
        Ok(value) => value,
        Err(error) => return Response::text(400, "Bad Request", &error),
    };
    match library.list(query.as_deref(), stage.as_deref()) {
        Ok(prompts) => Response::json(
            200,
            "OK",
            &serde_json::json!({
                "schemaVersion": 1,
                "prompts": prompts,
                "count": prompts.len()
            })
            .to_string(),
        ),
        Err(error) => library_error_response(error),
    }
}

fn query_parameter(query: &str, key: &str) -> Result<Option<String>, String> {
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(name)? == key {
            return Ok(Some(percent_decode(value)?));
        }
    }
    Ok(None)
}

fn percent_decode(value: &str) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => decoded.push(b' '),
            b'%' if index + 2 < bytes.len() => {
                let high = hex_value(bytes[index + 1])
                    .ok_or_else(|| "query contains an invalid percent escape".to_owned())?;
                let low = hex_value(bytes[index + 2])
                    .ok_or_else(|| "query contains an invalid percent escape".to_owned())?;
                decoded.push(high * 16 + low);
                index += 2;
            }
            b'%' => return Err("query contains an incomplete percent escape".to_owned()),
            value => decoded.push(value),
        }
        index += 1;
    }
    String::from_utf8(decoded).map_err(|_| "query is not valid UTF-8".to_owned())
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn library_error_response(error: io::Error) -> Response {
    Response::json(
        503,
        "Service Unavailable",
        &serde_json::json!({
            "status": "error",
            "error": {
                "code": "PROMPT_LIBRARY_UNAVAILABLE",
                "message": error.to_string(),
                "retryable": true
            }
        })
        .to_string(),
    )
}

fn api_draft(
    request: &Request,
    provider: &dyn ContractProvider,
    library: &PromptStore,
) -> Response {
    if request.body.len() > MAX_PROVIDER_REQUEST_BYTES {
        return Response::text(
            413,
            "Content Too Large",
            "provider request body exceeds the bounded protocol limit",
        );
    }
    if !request
        .headers
        .get("content-type")
        .is_some_and(|value| content_type_is_json(value))
    {
        return Response::text(
            415,
            "Unsupported Media Type",
            "content-type must be application/json",
        );
    }
    let input = match std::str::from_utf8(&request.body) {
        Ok(input) => input,
        Err(_) => return Response::text(400, "Bad Request", "request body must be UTF-8"),
    };
    let provider_request: ProviderRequest = match serde_json::from_str(input) {
        Ok(value) => value,
        Err(error) => {
            return Response::json(
                400,
                "Bad Request",
                &serde_json::json!({
                    "status": "error",
                    "error": {
                        "code": "PROVIDER_REQUEST_INVALID",
                        "message": format!("provider request JSON is invalid: {error}"),
                        "retryable": false
                    }
                })
                .to_string(),
            );
        }
    };
    if let Err(message) = provider_request.validate() {
        return Response::json(
            400,
            "Bad Request",
            &serde_json::json!({
                "status": "error",
                "error": {
                    "code": "PROVIDER_REQUEST_INVALID",
                    "message": message,
                    "retryable": false
                }
            })
            .to_string(),
        );
    }
    match draft(provider, &provider_request) {
        Ok(DraftResponse::Question {
            provider,
            question,
            reason,
            suggested_answers,
        }) => {
            let response = DraftResponse::Question {
                provider,
                question,
                reason,
                suggested_answers,
            };
            match serde_json::to_string(&response) {
                Ok(body) => Response::json(200, "OK", &body),
                Err(_) => Response::json(
                    500,
                    "Internal Server Error",
                    r#"{"status":"error","error":{"code":"RESPONSE_SERIALIZATION_FAILED","message":"draft response could not be serialized","retryable":false}}"#,
                ),
            }
        }
        Ok(DraftResponse::Compiled {
            provider,
            contract,
            prompt,
            rendering,
        }) => {
            let stage = match stage_program::stage_for_request(&provider_request) {
                Ok(stage) => stage,
                Err(error) => return Response::text(400, "Bad Request", &error),
            };
            let saved = match library.save_compiled(
                &prompt,
                &contract,
                &provider,
                Some(&rendering),
                stage.map(|item| item.id.as_str()),
                stage.map(|item| item.name.as_str()),
            ) {
                Ok(record) => record,
                Err(error) => return library_error_response(error),
            };
            let response = serde_json::json!({
                "status": "compiled",
                "provider": provider,
                "contract": contract,
                "prompt": prompt,
                "rendering": rendering,
                "library": {
                    "id": saved.id,
                    "title": saved.title,
                    "stageId": saved.stage_id,
                    "stageName": saved.stage_name,
                    "createdAt": saved.created_at,
                    "lastUsedAt": saved.last_used_at,
                    "useCount": saved.use_count
                }
            });
            Response::json(200, "OK", &response.to_string())
        }
        Err(error) => {
            let status = if error.retryable { 503 } else { 502 };
            let reason = if error.retryable {
                "Service Unavailable"
            } else {
                "Bad Gateway"
            };
            Response::json(status, reason, &error.to_json().to_string())
        }
    }
}

fn api_contract(request: &Request, compile: bool) -> Response {
    if !request
        .headers
        .get("content-type")
        .is_some_and(|value| content_type_is_json(value))
    {
        return Response::text(
            415,
            "Unsupported Media Type",
            "content-type must be application/json",
        );
    }
    let input = match std::str::from_utf8(&request.body) {
        Ok(input) => input,
        Err(_) => return Response::text(400, "Bad Request", "request body must be UTF-8"),
    };
    let outcome = if compile {
        compile_text(input)
    } else {
        validate_text(input)
    };
    Response::json(200, "OK", &outcome.to_json().to_pretty_string())
}

fn content_type_is_json(value: &str) -> bool {
    value
        .split(';')
        .next()
        .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"))
}

fn host_allowed(host: &str, local: SocketAddr) -> bool {
    let host = host.trim();
    if host.eq_ignore_ascii_case(&local.to_string()) {
        return true;
    }
    let port = local.port();
    host.eq_ignore_ascii_case(&format!("localhost:{port}"))
        || host.eq_ignore_ascii_case(&format!("127.0.0.1:{port}"))
        || host.eq_ignore_ascii_case(&format!("[::1]:{port}"))
}

fn origin_allowed(origin: &str, local: SocketAddr) -> bool {
    origin
        .strip_prefix("http://")
        .is_some_and(|authority| !authority.contains('/') && host_allowed(authority, local))
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

struct Response {
    status: u16,
    reason: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
    cache_control: &'static str,
}

impl Response {
    fn asset(content_type: &'static str, body: &str) -> Self {
        Self {
            status: 200,
            reason: "OK",
            content_type,
            body: body.as_bytes().to_vec(),
            cache_control: "no-cache",
        }
    }

    fn json(status: u16, reason: &'static str, body: &str) -> Self {
        Self {
            status,
            reason,
            content_type: "application/json; charset=utf-8",
            body: body.as_bytes().to_vec(),
            cache_control: "no-store",
        }
    }

    fn text(status: u16, reason: &'static str, body: &str) -> Self {
        Self {
            status,
            reason,
            content_type: "text/plain; charset=utf-8",
            body: body.as_bytes().to_vec(),
            cache_control: "no-store",
        }
    }

    fn write_to(&self, stream: &mut TcpStream) -> io::Result<()> {
        write!(
            stream,
            "HTTP/1.1 {} {}\r\n\
Content-Type: {}\r\n\
Content-Length: {}\r\n\
Connection: close\r\n\
Cache-Control: {}\r\n\
Content-Security-Policy: default-src 'self'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'\r\n\
Cross-Origin-Opener-Policy: same-origin\r\n\
Cross-Origin-Resource-Policy: same-origin\r\n\
Permissions-Policy: camera=(), microphone=(), geolocation=()\r\n\
Referrer-Policy: no-referrer\r\n\
X-Content-Type-Options: nosniff\r\n\r\n",
            self.status,
            self.reason,
            self.content_type,
            self.body.len(),
            self.cache_control,
        )?;
        stream.write_all(&self.body)?;
        stream.flush()
    }
}

#[cfg(target_os = "macos")]
fn open_url(url: &str) -> io::Result<()> {
    let status = crate::provider::spawn_process(Command::new("open").arg(url))?.wait()?;
    require_success(status, "open")
}

#[cfg(target_os = "windows")]
fn open_url(url: &str) -> io::Result<()> {
    require_success(
        Command::new("cmd")
            .args(["/C", "start", "", url])
            .status()?,
        "cmd /C start",
    )
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_url(url: &str) -> io::Result<()> {
    require_success(Command::new("xdg-open").arg(url).status()?, "xdg-open")
}

#[cfg(any(unix, target_os = "windows"))]
fn require_success(status: std::process::ExitStatus, command: &str) -> io::Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{command} exited with status {status}"
        )))
    }
}

#[cfg(not(any(unix, target_os = "windows")))]
fn open_url(_url: &str) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "automatic browser opening is unsupported on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestProvider;

    impl ContractProvider for TestProvider {
        fn generate(
            &self,
            request: &ProviderRequest,
        ) -> Result<crate::provider_protocol::ProviderEnvelope, crate::provider::ProviderClientError>
        {
            Ok(crate::provider_protocol::ProviderEnvelope::Ok {
                schema_version: crate::provider_protocol::PROVIDER_SCHEMA_VERSION,
                request_id: request.request_id.clone(),
                provider: crate::provider_protocol::ProviderMetadata {
                    adapter: "test".to_owned(),
                    model: "test".to_owned(),
                    attempts: 1,
                    usage: None,
                },
                result: crate::provider_protocol::ProviderResult::Question {
                    question: "성공 상태는 무엇인가요?".to_owned(),
                    reason: crate::provider_protocol::ClarificationReason::Success,
                    suggested_answers: Vec::new(),
                },
            })
        }
    }

    fn request(method: &str, path: &str, body: &[u8]) -> Request {
        Request {
            method: method.to_owned(),
            path: path.to_owned(),
            query: String::new(),
            headers: BTreeMap::from([
                ("host".to_owned(), "127.0.0.1:37421".to_owned()),
                ("content-type".to_owned(), "application/json".to_owned()),
            ]),
            body: body.to_vec(),
        }
    }

    #[test]
    fn non_loopback_host_is_rejected() {
        assert!(!host_allowed(
            "example.com:37421",
            "127.0.0.1:37421".parse().expect("address")
        ));
    }

    #[test]
    fn health_is_available_on_loopback() {
        let library = PromptStore::memory();
        let response = route(
            &request("GET", "/health", b""),
            "127.0.0.1:37421".parse().expect("address"),
            &TestProvider,
            &library,
        );
        assert_eq!(response.status, 200);
        assert_eq!(
            response.body,
            b"{\"status\":\"ok\",\"provider\":\"configured\"}\n"
        );
    }

    #[test]
    fn cross_origin_request_is_rejected() {
        let library = PromptStore::memory();
        let mut request = request("POST", "/api/compile", EXAMPLE_JSON.as_bytes());
        request
            .headers
            .insert("origin".to_owned(), "http://example.com".to_owned());
        let response = route(
            &request,
            "127.0.0.1:37421".parse().expect("address"),
            &TestProvider,
            &library,
        );
        assert_eq!(response.status, 403);
    }

    #[test]
    fn compile_api_requires_json_content_type() {
        let library = PromptStore::memory();
        let mut request = request("POST", "/api/compile", EXAMPLE_JSON.as_bytes());
        request
            .headers
            .insert("content-type".to_owned(), "text/plain".to_owned());
        let response = route(
            &request,
            "127.0.0.1:37421".parse().expect("address"),
            &TestProvider,
            &library,
        );
        assert_eq!(response.status, 415);
    }

    #[test]
    fn compile_api_returns_a_valid_outcome() {
        let library = PromptStore::memory();
        let response = route(
            &request("POST", "/api/compile", EXAMPLE_JSON.as_bytes()),
            "127.0.0.1:37421".parse().expect("address"),
            &TestProvider,
            &library,
        );
        assert_eq!(response.status, 200);
        let value =
            crate::json::parse(std::str::from_utf8(&response.body).expect("UTF-8")).expect("JSON");
        assert_eq!(
            value
                .as_object()
                .and_then(|root| root.get("status"))
                .and_then(JsonValue::as_str),
            Some("valid")
        );
    }
}
