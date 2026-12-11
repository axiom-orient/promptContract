use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering};

pub const PROVIDER_SCHEMA_VERSION: u8 = 1;
pub const PROVIDER_OPERATION: &str = "draft-development-contract";
pub const MAX_PROVIDER_ATTEMPTS: u8 = 3;
pub const MAX_PROVIDER_REQUEST_BYTES: usize = 128 * 1024;
pub const MAX_PROVIDER_RESPONSE_BYTES: usize = 1024 * 1024;
pub const MAX_PROVIDER_STDERR_BYTES: usize = 64 * 1024;
pub const MAX_CONVERSATION_MESSAGES: usize = 24;
pub const MAX_MESSAGE_BYTES: usize = 8 * 1024;
pub const MAX_SIMPLE_REQUEST_BYTES: usize = MAX_MESSAGE_BYTES;
pub const MAX_SIMPLE_REQUEST_CHARS: usize = MAX_SIMPLE_REQUEST_BYTES / 4;
pub const MAX_CONVERSATION_BYTES: usize = 96 * 1024;
pub const MAX_QUESTION_BYTES: usize = 600;
pub const MAX_SUGGESTED_ANSWERS: usize = 4;
pub const MAX_EXTRA_CONTEXT_CHARS: usize = 4_000;
pub const MAX_ERROR_MESSAGE_CHARS: usize = 2_000;
static NEXT_SIMPLE_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderRequest {
    pub schema_version: u8,
    pub operation: String,
    pub request_id: String,
    pub conversation: Vec<ConversationMessage>,
    pub settings: ProviderSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_contract: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConversationMessage {
    pub role: ConversationRole,
    pub content: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConversationRole {
    User,
    Assistant,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderSettings {
    pub workspace: String,
    pub response_language: ResponseLanguage,
    pub permission: PermissionPreference,
    pub mental_models: MentalModelPreference,
    #[serde(default)]
    pub prompt_options: crate::prompt_profile::PromptOptions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_context: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResponseLanguage {
    Ko,
    En,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PermissionPreference {
    Auto,
    ReadOnly,
    LocalWrite,
    ExternalSideEffect,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MentalModelPreference {
    Auto,
    Off,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProviderEnvelope {
    Ok {
        #[serde(rename = "schemaVersion")]
        schema_version: u8,
        #[serde(rename = "requestId")]
        request_id: String,
        provider: ProviderMetadata,
        result: ProviderResult,
    },
    Error {
        #[serde(rename = "schemaVersion")]
        schema_version: u8,
        #[serde(rename = "requestId")]
        request_id: String,
        error: ProviderErrorBody,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderMetadata {
    pub adapter: String,
    pub model: String,
    pub attempts: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ProviderUsage>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderUsage {
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_output_tokens: u64,
    pub total_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_context_window: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProviderResult {
    Question {
        question: String,
        reason: ClarificationReason,
        #[serde(
            rename = "suggestedAnswers",
            default,
            skip_serializing_if = "Vec::is_empty"
        )]
        suggested_answers: Vec<String>,
    },
    Contract {
        contract: Value,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ClarificationReason {
    Target,
    Success,
    Authority,
    Metric,
    Conflict,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderErrorBody {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl ProviderRequest {
    /// Build the canonical one-message request used by the easy CLI and MCP
    /// paths. Full `ProviderRequest` JSON remains the wire-compatible escape
    /// hatch for callers that need a conversation or explicit settings.
    pub fn from_simple_request(request: &str) -> Result<Self, String> {
        let content = request.trim();
        validate_text("request", content, MAX_SIMPLE_REQUEST_BYTES)?;
        if content.chars().count() > MAX_SIMPLE_REQUEST_CHARS {
            return Err(format!(
                "request must contain at most {MAX_SIMPLE_REQUEST_CHARS} characters"
            ));
        }
        let value = Self {
            schema_version: PROVIDER_SCHEMA_VERSION,
            operation: PROVIDER_OPERATION.to_owned(),
            request_id: next_simple_request_id(),
            conversation: vec![ConversationMessage {
                role: ConversationRole::User,
                content: content.to_owned(),
            }],
            settings: ProviderSettings {
                workspace: ".".to_owned(),
                response_language: infer_response_language(content),
                permission: PermissionPreference::Auto,
                mental_models: MentalModelPreference::Auto,
                prompt_options: Default::default(),
                extra_context: None,
            },
            current_contract: None,
        };
        value.validate()?;
        Ok(value)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != PROVIDER_SCHEMA_VERSION {
            return Err(format!("schemaVersion must be {PROVIDER_SCHEMA_VERSION}"));
        }
        if self.operation != PROVIDER_OPERATION {
            return Err(format!("operation must be {PROVIDER_OPERATION:?}"));
        }
        validate_identifier("requestId", &self.request_id, 8, 128)?;
        if self.conversation.is_empty() || self.conversation.len() > MAX_CONVERSATION_MESSAGES {
            return Err(format!(
                "conversation must contain 1..={MAX_CONVERSATION_MESSAGES} messages"
            ));
        }
        if self.conversation.last().map(|item| item.role) != Some(ConversationRole::User) {
            return Err("conversation must end with a user message".to_owned());
        }
        let mut total = 0usize;
        let mut previous = None;
        for (index, message) in self.conversation.iter().enumerate() {
            validate_text(
                &format!("conversation[{index}].content"),
                &message.content,
                MAX_MESSAGE_BYTES,
            )?;
            total = total.saturating_add(message.content.len());
            if previous == Some(message.role) {
                return Err(format!(
                    "conversation[{index}].role must alternate between user and assistant"
                ));
            }
            previous = Some(message.role);
        }
        if total > MAX_CONVERSATION_BYTES {
            return Err(format!(
                "conversation text exceeds the {MAX_CONVERSATION_BYTES}-byte limit"
            ));
        }
        validate_text("settings.workspace", &self.settings.workspace, 1000)?;
        if let Some(context) = &self.settings.extra_context {
            validate_optional_text("settings.extraContext", context, MAX_EXTRA_CONTEXT_CHARS)?;
            crate::stage_program::stage_for_request(self)?;
        }
        if let Some(contract) = &self.current_contract
            && !contract.is_object()
        {
            return Err("currentContract must be an object when supplied".to_owned());
        }
        Ok(())
    }
}

/// Enforce the user-authorized authority ceiling at every provider boundary.
/// Provider output is untrusted even after it satisfies the contract schema.
pub fn validate_provider_authority_fit(
    contract: &Value,
    request: &ProviderRequest,
) -> Result<(), String> {
    let authority = contract
        .pointer("/authority/maximum_level")
        .and_then(Value::as_str)
        .ok_or_else(|| "provider contract is missing authority.maximum_level".to_owned())?;
    let allowed = match request.settings.permission {
        PermissionPreference::ReadOnly => authority == "read_only",
        PermissionPreference::LocalWrite => matches!(authority, "read_only" | "local_write"),
        PermissionPreference::ExternalSideEffect => {
            matches!(
                authority,
                "read_only" | "local_write" | "external_side_effect"
            )
        }
        PermissionPreference::Auto if explicitly_requires_read_only(request) => {
            authority == "read_only"
        }
        PermissionPreference::Auto => matches!(authority, "read_only" | "local_write"),
    };
    if allowed {
        Ok(())
    } else {
        Err(format!(
            "authority.maximum_level `{authority}` exceeds the user-authorized {:?} boundary",
            request.settings.permission
        ))
    }
}

fn user_text(request: &ProviderRequest) -> String {
    request
        .conversation
        .iter()
        .filter(|message| message.role == ConversationRole::User)
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase()
}

fn explicitly_requires_read_only(request: &ProviderRequest) -> bool {
    let text = user_text(request);
    [
        "read-only",
        "read only",
        "do not edit",
        "do not modify",
        "no edits",
        "읽기 전용",
        "수정하지",
        "변경하지",
        "분석만",
        "검토만",
    ]
    .iter()
    .any(|term| text.contains(term))
}

fn next_simple_request_id() -> String {
    format!(
        "simple-{}-{}",
        std::process::id(),
        NEXT_SIMPLE_REQUEST_ID.fetch_add(1, Ordering::Relaxed)
    )
}

fn infer_response_language(request: &str) -> ResponseLanguage {
    if request.chars().any(|character| {
        matches!(
            character,
            '\u{1100}'..='\u{11ff}'
                | '\u{3130}'..='\u{318f}'
                | '\u{a960}'..='\u{a97f}'
                | '\u{ac00}'..='\u{d7ff}'
        )
    }) {
        ResponseLanguage::Ko
    } else {
        ResponseLanguage::En
    }
}

impl ProviderEnvelope {
    pub fn validate_for(&self, request_id: &str) -> Result<(), String> {
        match self {
            Self::Ok {
                schema_version,
                request_id: actual,
                provider,
                result,
            } => {
                validate_envelope_identity(*schema_version, actual, request_id)?;
                validate_identifier("provider.adapter", &provider.adapter, 1, 64)?;
                validate_identifier("provider.model", &provider.model, 1, 128)?;
                if !(1..=MAX_PROVIDER_ATTEMPTS).contains(&provider.attempts) {
                    return Err(format!(
                        "provider.attempts must be between 1 and {MAX_PROVIDER_ATTEMPTS}"
                    ));
                }
                match result {
                    ProviderResult::Question {
                        question,
                        suggested_answers,
                        ..
                    } => {
                        validate_text("result.question", question, MAX_QUESTION_BYTES)?;
                        if suggested_answers.len() > MAX_SUGGESTED_ANSWERS {
                            return Err(format!(
                                "result.suggestedAnswers must contain at most {MAX_SUGGESTED_ANSWERS} entries"
                            ));
                        }
                        for (index, answer) in suggested_answers.iter().enumerate() {
                            validate_text(
                                &format!("result.suggestedAnswers[{index}]"),
                                answer,
                                160,
                            )?;
                        }
                    }
                    ProviderResult::Contract { contract } if !contract.is_object() => {
                        return Err("result.contract must be an object".to_owned());
                    }
                    ProviderResult::Contract { .. } => {}
                }
                Ok(())
            }
            Self::Error {
                schema_version,
                request_id: actual,
                error,
            } => {
                validate_envelope_identity(*schema_version, actual, request_id)?;
                validate_identifier("error.code", &error.code, 1, 96)?;
                validate_error_message(&error.message)
            }
        }
    }
}

fn validate_envelope_identity(
    schema_version: u8,
    actual_request_id: &str,
    expected_request_id: &str,
) -> Result<(), String> {
    if schema_version != PROVIDER_SCHEMA_VERSION {
        return Err(format!(
            "provider response schemaVersion must be {PROVIDER_SCHEMA_VERSION}"
        ));
    }
    if actual_request_id != expected_request_id {
        return Err("provider response requestId does not match the request".to_owned());
    }
    Ok(())
}

fn validate_identifier(
    name: &str,
    value: &str,
    minimum: usize,
    maximum: usize,
) -> Result<(), String> {
    if !(minimum..=maximum).contains(&value.len())
        || value.chars().any(|character| character.is_control())
        || value.trim() != value
    {
        return Err(format!(
            "{name} must contain {minimum}..={maximum} trimmed, non-control bytes"
        ));
    }
    Ok(())
}

fn validate_text(name: &str, value: &str, maximum: usize) -> Result<(), String> {
    if value.trim().is_empty() || value.len() > maximum || has_disallowed_control(value) {
        return Err(format!(
            "{name} must contain 1..={maximum} bytes and no control characters other than line breaks and tabs"
        ));
    }
    Ok(())
}

fn validate_optional_text(name: &str, value: &str, maximum: usize) -> Result<(), String> {
    if value.chars().count() > maximum || has_disallowed_control(value) {
        return Err(format!(
            "{name} must contain at most {maximum} characters and no control characters other than line breaks and tabs"
        ));
    }
    Ok(())
}

fn validate_error_message(value: &str) -> Result<(), String> {
    if value.trim().is_empty()
        || value.chars().count() > MAX_ERROR_MESSAGE_CHARS
        || has_disallowed_control(value)
    {
        return Err(format!(
            "error.message must contain 1..={MAX_ERROR_MESSAGE_CHARS} characters and no control characters other than line breaks and tabs"
        ));
    }
    Ok(())
}

fn has_disallowed_control(value: &str) -> bool {
    value
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ProviderRequest {
        ProviderRequest {
            schema_version: PROVIDER_SCHEMA_VERSION,
            operation: PROVIDER_OPERATION.to_owned(),
            request_id: "request-0001".to_owned(),
            conversation: vec![ConversationMessage {
                role: ConversationRole::User,
                content: "결제 중복 처리 버그를 고쳐줘.".to_owned(),
            }],
            settings: ProviderSettings {
                workspace: ".".to_owned(),
                response_language: ResponseLanguage::Ko,
                permission: PermissionPreference::Auto,
                mental_models: MentalModelPreference::Auto,
                prompt_options: Default::default(),
                extra_context: None,
            },
            current_contract: None,
        }
    }

    #[test]
    fn accepts_bounded_request() {
        assert!(request().validate().is_ok());
    }

    #[test]
    fn simple_request_uses_canonical_defaults_and_infers_language() {
        let korean = ProviderRequest::from_simple_request("  결제 중복 처리를 고쳐줘.\n")
            .expect("Korean simple request");
        assert!(korean.request_id.starts_with("simple-"));
        assert_eq!(korean.conversation[0].content, "결제 중복 처리를 고쳐줘.");
        assert_eq!(korean.settings.workspace, ".");
        assert_eq!(korean.settings.response_language, ResponseLanguage::Ko);
        assert_eq!(korean.settings.permission, PermissionPreference::Auto);
        assert_eq!(korean.settings.mental_models, MentalModelPreference::Auto);

        let english = ProviderRequest::from_simple_request("Fix the duplicate payment flow")
            .expect("English simple request");
        assert_eq!(english.settings.response_language, ResponseLanguage::En);
    }

    #[test]
    fn simple_request_rejects_blank_and_oversized_input() {
        assert!(ProviderRequest::from_simple_request(" \n\t").is_err());
        assert!(
            ProviderRequest::from_simple_request(&"x".repeat(MAX_SIMPLE_REQUEST_BYTES + 1))
                .is_err()
        );
        assert!(
            ProviderRequest::from_simple_request(&"한".repeat(MAX_SIMPLE_REQUEST_CHARS + 1))
                .is_err()
        );
        assert!(
            ProviderRequest::from_simple_request(&"😀".repeat(MAX_SIMPLE_REQUEST_CHARS)).is_ok()
        );
    }

    #[test]
    fn extra_context_uses_the_schema_character_limit() {
        let mut value = request();
        value.settings.extra_context = Some("한".repeat(MAX_EXTRA_CONTEXT_CHARS));
        assert!(value.validate().is_ok());

        value.settings.extra_context = Some("한".repeat(MAX_EXTRA_CONTEXT_CHARS + 1));
        assert!(
            value
                .validate()
                .expect_err("one character over the limit must fail")
                .contains("characters")
        );
    }

    #[test]
    fn requires_alternating_conversation_ending_in_user() {
        let mut value = request();
        value.conversation.push(ConversationMessage {
            role: ConversationRole::User,
            content: "추가 요청".to_owned(),
        });
        assert!(value.validate().is_err());

        value.conversation[1].role = ConversationRole::Assistant;
        assert!(value.validate().is_err());
    }

    #[test]
    fn unknown_provider_fields_are_rejected() {
        let value = r#"{"status":"ok","schemaVersion":1,"requestId":"request-0001","provider":{"adapter":"test","model":"test","attempts":1},"result":{"type":"question","question":"완료 기준은?","reason":"success","unexpected":true}}"#;
        assert!(serde_json::from_str::<ProviderEnvelope>(value).is_err());
    }

    #[test]
    fn response_request_identity_is_mandatory() {
        let value = ProviderEnvelope::Ok {
            schema_version: PROVIDER_SCHEMA_VERSION,
            request_id: "other-0001".to_owned(),
            provider: ProviderMetadata {
                adapter: "vergerail".to_owned(),
                model: "model".to_owned(),
                attempts: 1,
                usage: None,
            },
            result: ProviderResult::Question {
                question: "어떤 결과가 성공인가요?".to_owned(),
                reason: ClarificationReason::Success,
                suggested_answers: Vec::new(),
            },
        };
        assert!(value.validate_for("request-0001").is_err());
    }

    #[test]
    fn provider_attempt_boundary_accepts_three_and_rejects_four() {
        let response = |attempts| ProviderEnvelope::Ok {
            schema_version: PROVIDER_SCHEMA_VERSION,
            request_id: "request-0001".to_owned(),
            provider: ProviderMetadata {
                adapter: "vergerail".to_owned(),
                model: "model".to_owned(),
                attempts,
                usage: None,
            },
            result: ProviderResult::Question {
                question: "어떤 결과가 성공인가요?".to_owned(),
                reason: ClarificationReason::Success,
                suggested_answers: Vec::new(),
            },
        };

        assert!(
            response(MAX_PROVIDER_ATTEMPTS)
                .validate_for("request-0001")
                .is_ok()
        );
        assert_eq!(
            response(MAX_PROVIDER_ATTEMPTS + 1)
                .validate_for("request-0001")
                .expect_err("attempt four must exceed the protocol bound"),
            "provider.attempts must be between 1 and 3"
        );
    }

    #[test]
    fn error_message_uses_the_schema_character_limit() {
        let value = ProviderEnvelope::Error {
            schema_version: PROVIDER_SCHEMA_VERSION,
            request_id: "request-0001".to_owned(),
            error: ProviderErrorBody {
                code: "PROVIDER_FAILURE".to_owned(),
                message: "한".repeat(MAX_ERROR_MESSAGE_CHARS),
                retryable: false,
                details: None,
            },
        };
        assert!(value.validate_for("request-0001").is_ok());
    }
}
