use crate::contract::{ContractRequest, compile_contract, compile_contract_with_options};
use crate::json::{JsonValue, parse};
use crate::mental_models::registry_json;
use crate::outcome::{COMPILER_ID, CompilationOutcome, Diagnostic};
use crate::prompt_profile::PromptOptions;

pub(crate) const MAX_INPUT_BYTES: usize = 1024 * 1024;
pub(crate) const EXAMPLE_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/queue-repair.json"
));
const CONTRACT_SCHEMA_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/schemas/contract.schema.json"
));
const OUTCOME_SCHEMA_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/schemas/outcome.schema.json"
));

pub(crate) fn compile_text(input: &str) -> CompilationOutcome {
    if input.len() > MAX_INPUT_BYTES {
        return CompilationOutcome::invalid(
            Diagnostic::error(
                "INPUT_TOO_LARGE",
                "$",
                format!(
                    "input is {} bytes; the maximum is {MAX_INPUT_BYTES} bytes",
                    input.len()
                ),
            ),
            error_metadata("size"),
        );
    }
    match parse(input) {
        Ok(value) => compile_value(value),
        Err(error) => CompilationOutcome::invalid(
            Diagnostic::error(
                "JSON_INVALID",
                "$",
                format!(
                    "{} at line {}, column {} (byte {})",
                    error.message, error.line, error.column, error.offset
                ),
            ),
            error_metadata("json"),
        ),
    }
}

pub(crate) fn compile_value(value: JsonValue) -> CompilationOutcome {
    if value.as_object().is_some_and(|fields| {
        fields.contains_key("contract") || fields.contains_key("promptOptions")
    }) {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Input {
            contract: serde_json::Value,
            prompt_options: PromptOptions,
        }
        return match serde_json::from_str::<Input>(&value.to_compact_string()) {
            Ok(input) => compile_value_with_options(
                parse(&input.contract.to_string()).expect("serde JSON parses"),
                &input.prompt_options,
            ),
            Err(error) => CompilationOutcome::invalid(
                Diagnostic::error("PROMPT_OPTIONS_INVALID", "$", error.to_string()),
                error_metadata("prompt_options"),
            ),
        };
    }
    match ContractRequest::from_json(value) {
        Ok(request) => compile_contract(&request),
        Err(error) => CompilationOutcome::invalid(
            Diagnostic::error("CONTRACT_DECODE_FAILED", error.path, error.message),
            error_metadata("contract"),
        ),
    }
}

pub(crate) fn compile_value_with_options(
    value: JsonValue,
    options: &PromptOptions,
) -> CompilationOutcome {
    match ContractRequest::from_json(value) {
        Ok(request) => compile_contract_with_options(&request, options),
        Err(error) => CompilationOutcome::invalid(
            Diagnostic::error("CONTRACT_DECODE_FAILED", error.path, error.message),
            error_metadata("contract"),
        ),
    }
}

pub(crate) fn compilation_schema() -> JsonValue {
    parse(include_str!("../schemas/compilation-input.schema.json"))
        .expect("compilation input schema")
}

pub(crate) fn validate_text(input: &str) -> CompilationOutcome {
    compile_text(input).without_prompt()
}

pub(crate) fn validate_value(value: JsonValue) -> CompilationOutcome {
    compile_value(value).without_prompt()
}

pub(crate) fn contract_schema() -> JsonValue {
    parse(CONTRACT_SCHEMA_JSON).expect("checked-in contract schema must be valid JSON")
}

pub(crate) fn outcome_schema() -> JsonValue {
    parse(OUTCOME_SCHEMA_JSON).expect("checked-in outcome schema must be valid JSON")
}

pub(crate) fn mental_model_catalog() -> JsonValue {
    registry_json()
}

#[cfg(test)]
pub(crate) fn example_value() -> JsonValue {
    parse(EXAMPLE_JSON).expect("checked-in example must be valid JSON")
}

fn error_metadata(stage: &str) -> JsonValue {
    JsonValue::object([
        ("compiler", JsonValue::from(COMPILER_ID)),
        ("failed_stage", JsonValue::from(stage)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_in_example_compiles() {
        let outcome = compile_text(EXAMPLE_JSON);
        assert!(outcome.is_valid(), "{:#?}", outcome.diagnostics);
        assert!(outcome.prompt.is_some());
    }

    #[test]
    fn schemas_are_valid_json_objects() {
        assert!(contract_schema().as_object().is_some());
        assert!(outcome_schema().as_object().is_some());
    }

    #[test]
    fn published_contract_schema_tracks_the_mental_model_registry() {
        let schema = contract_schema();
        let mental_models = schema
            .as_object()
            .and_then(|root| root.get("properties"))
            .and_then(JsonValue::as_object)
            .and_then(|properties| properties.get("mental_models"))
            .and_then(JsonValue::as_object)
            .expect("contract schema must describe mental_models");
        let published = mental_models
            .get("items")
            .and_then(JsonValue::as_object)
            .and_then(|items| items.get("properties"))
            .and_then(JsonValue::as_object)
            .and_then(|properties| properties.get("id"))
            .and_then(JsonValue::as_object)
            .and_then(|id| id.get("enum"))
            .expect("published id enum must exist");
        let registered = JsonValue::strings(
            crate::mental_models::registry()
                .iter()
                .map(|definition| definition.id),
        );
        assert_eq!(
            *published, registered,
            "schemas/contract.schema.json id enum drifted from the registry"
        );
        assert_eq!(
            mental_models.get("maxItems"),
            Some(&JsonValue::from(crate::mental_models::MAX_SELECTED as u64)),
            "published mental-model bound drifted from MAX_SELECTED"
        );
    }

    #[test]
    fn invalid_json_is_a_structured_invalid_outcome() {
        let outcome = compile_text("{");
        assert!(!outcome.is_valid());
        assert_eq!(outcome.diagnostics[0].code, "JSON_INVALID");
    }

    #[test]
    fn successful_and_failed_outcomes_report_the_same_compiler_id() {
        for outcome in [compile_text(EXAMPLE_JSON), compile_text("{")] {
            assert_eq!(
                outcome
                    .metadata
                    .as_object()
                    .and_then(|metadata| metadata.get("compiler"))
                    .and_then(JsonValue::as_str),
                Some(COMPILER_ID)
            );
        }
    }

    #[test]
    fn retired_secondary_mode_is_rejected() {
        let mut example = example_value();
        let root = match &mut example {
            JsonValue::Object(root) => root,
            _ => panic!("example must be an object"),
        };
        let classification = match root.get_mut("classification") {
            Some(JsonValue::Object(classification)) => classification,
            _ => panic!("classification must be an object"),
        };
        classification.insert("secondary_mode".to_owned(), JsonValue::from("maintainer"));
        let outcome = compile_value(example);
        assert!(!outcome.is_valid());
        assert_eq!(outcome.diagnostics[0].code, "CONTRACT_DECODE_FAILED");
    }

    #[test]
    fn compilation_envelope_is_strict_and_preserves_target() {
        let contract: serde_json::Value = serde_json::from_str(EXAMPLE_JSON).unwrap();
        let input = serde_json::json!({"contract": contract, "promptOptions": {
            "target": {"type": "previous"}, "case": "debugging"
        }});
        let outcome = compile_text(&input.to_string());
        assert!(outcome.is_valid());
        assert!(outcome.prompt.unwrap().contains("## Observable workflow"));
        let mut invalid = input;
        invalid["unexpected"] = serde_json::json!(true);
        assert_eq!(
            compile_text(&invalid.to_string()).diagnostics[0].code,
            "PROMPT_OPTIONS_INVALID"
        );
        let duplicate = format!(
            "{{\"contract\":{EXAMPLE_JSON},\"promptOptions\":{{}},\"promptOptions\":{{}}}}"
        );
        assert_eq!(compile_text(&duplicate).diagnostics[0].code, "JSON_INVALID");
    }
}
