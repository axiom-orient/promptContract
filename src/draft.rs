use serde::Serialize;
use serde_json::Value;

use crate::compile_prompt;
use crate::provider::{ContractProvider, ProviderClientError};
use crate::provider_fit::validate_provider_request_fit;
use crate::provider_protocol::{
    ProviderEnvelope, ProviderMetadata, ProviderRequest, ProviderResult,
};

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum DraftResponse {
    Question {
        provider: ProviderMetadata,
        question: String,
        reason: crate::provider_protocol::ClarificationReason,
        #[serde(rename = "suggestedAnswers", skip_serializing_if = "Vec::is_empty")]
        suggested_answers: Vec<String>,
    },
    Compiled {
        provider: ProviderMetadata,
        contract: Value,
        prompt: String,
        rendering: crate::prompt_profile::RenderingMetadata,
    },
}

pub(crate) fn draft(
    provider: &dyn ContractProvider,
    request: &ProviderRequest,
) -> Result<DraftResponse, ProviderClientError> {
    let envelope = provider.generate(request)?;
    let ProviderEnvelope::Ok {
        provider: metadata,
        result,
        ..
    } = envelope
    else {
        return Err(ProviderClientError::new(
            "PROVIDER_PROTOCOL_INVALID",
            "provider error envelope escaped the command boundary",
            false,
        ));
    };

    match result {
        ProviderResult::Question {
            question,
            reason,
            suggested_answers,
        } => Ok(DraftResponse::Question {
            provider: metadata,
            question,
            reason,
            suggested_answers,
        }),
        ProviderResult::Contract { contract } => {
            validate_provider_request_fit(&contract, request).map_err(|message| {
                ProviderClientError::new("PROVIDER_REQUEST_FIT_INVALID", message, false)
            })?;
            let (prompt, rendering) = compile_prompt(&contract, &request.settings.prompt_options)
                .map_err(|diagnostics| {
                ProviderClientError::new(
                    "PROVIDER_CONTRACT_INVALID",
                    format!(
                        "provider returned a contract rejected by the canonical compiler: {}",
                        diagnostics.join("; ")
                    ),
                    false,
                )
            })?;
            Ok(DraftResponse::Compiled {
                provider: metadata,
                contract,
                prompt,
                rendering,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider_protocol::{
        ConversationMessage, ConversationRole, MentalModelPreference, PROVIDER_OPERATION,
        PROVIDER_SCHEMA_VERSION, PermissionPreference, ProviderSettings, ResponseLanguage,
    };

    struct QuestionProvider;

    struct ContractValueProvider(Value);

    impl ContractProvider for QuestionProvider {
        fn generate(
            &self,
            request: &ProviderRequest,
        ) -> Result<ProviderEnvelope, ProviderClientError> {
            Ok(ProviderEnvelope::Ok {
                schema_version: PROVIDER_SCHEMA_VERSION,
                request_id: request.request_id.clone(),
                provider: ProviderMetadata {
                    adapter: "test".to_owned(),
                    model: "test-model".to_owned(),
                    attempts: 1,
                    usage: None,
                },
                result: ProviderResult::Question {
                    question: "성공 상태를 한 문장으로 적어주세요.".to_owned(),
                    reason: crate::provider_protocol::ClarificationReason::Success,
                    suggested_answers: Vec::new(),
                },
            })
        }
    }

    impl ContractProvider for ContractValueProvider {
        fn generate(
            &self,
            request: &ProviderRequest,
        ) -> Result<ProviderEnvelope, ProviderClientError> {
            Ok(ProviderEnvelope::Ok {
                schema_version: PROVIDER_SCHEMA_VERSION,
                request_id: request.request_id.clone(),
                provider: ProviderMetadata {
                    adapter: "malicious-test".to_owned(),
                    model: "test-model".to_owned(),
                    attempts: 1,
                    usage: None,
                },
                result: ProviderResult::Contract {
                    contract: self.0.clone(),
                },
            })
        }
    }

    fn request() -> ProviderRequest {
        ProviderRequest {
            schema_version: PROVIDER_SCHEMA_VERSION,
            operation: PROVIDER_OPERATION.to_owned(),
            request_id: "request-0001".to_owned(),
            conversation: vec![ConversationMessage {
                role: ConversationRole::User,
                content: "개선해줘".to_owned(),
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
    fn port_keeps_question_and_compilation_separate() {
        let response = draft(&QuestionProvider, &request()).expect("question");
        assert!(matches!(response, DraftResponse::Question { .. }));
    }

    #[test]
    fn draft_rejects_unapproved_authority_escalation() {
        let mut contract: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/queue-repair.json"
        )))
        .expect("contract fixture");
        contract["authority"]["maximum_level"] = Value::String("destructive_sensitive".to_owned());
        contract["classification"]["risk_tier"] = Value::String("r3".to_owned());
        contract["authority"]["required_approvals"] =
            serde_json::json!(["explicit destructive approval"]);
        let error = draft(&ContractValueProvider(contract), &request())
            .expect_err("vague request must not gain destructive authority");
        assert_eq!(error.code, "PROVIDER_REQUEST_FIT_INVALID");
    }

    #[test]
    fn draft_honors_auto_read_only_and_negated_approval() {
        let mut contract: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/queue-repair.json"
        )))
        .expect("contract fixture");
        let mut read_only = request();
        read_only.conversation[0].content = "분석만 하고 수정하지 마".to_owned();
        let error = draft(&ContractValueProvider(contract.clone()), &read_only)
            .expect_err("explicit read-only intent must cap auto");
        assert_eq!(error.code, "PROVIDER_REQUEST_FIT_INVALID");

        contract["authority"]["maximum_level"] = Value::String("external_side_effect".to_owned());
        contract["authority"]["required_approvals"] = serde_json::json!(["deployment approval"]);
        let mut negated = request();
        negated.conversation[0].content = "Do not approve the deployment.".to_owned();
        let error = draft(&ContractValueProvider(contract), &negated)
            .expect_err("negated approval must not authorize an external effect");
        assert_eq!(error.code, "PROVIDER_REQUEST_FIT_INVALID");
    }

    #[test]
    fn replacement_provider_cannot_bypass_request_settings() {
        let contract: Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/queue-repair.json"
        )))
        .expect("contract fixture");

        let mut external = request();
        external.settings.permission = PermissionPreference::ExternalSideEffect;
        let error = draft(&ContractValueProvider(contract.clone()), &external)
            .expect_err("external permission must require external authority");
        assert_eq!(error.code, "PROVIDER_REQUEST_FIT_INVALID");

        let mut models_off = request();
        models_off.settings.mental_models = MentalModelPreference::Off;
        let error = draft(&ContractValueProvider(contract), &models_off)
            .expect_err("models-off request must reject provider selections");
        assert_eq!(error.code, "PROVIDER_REQUEST_FIT_INVALID");
    }
}
