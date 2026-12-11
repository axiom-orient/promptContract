#![forbid(unsafe_code)]

mod app;
mod cli;
mod contract;
mod draft;
mod eval_record;
mod experiment;
mod json;
mod library;
mod mcp;
mod mental_models;
mod outcome;
pub mod prompt_profile;
mod provider;
mod provider_fit;
pub mod provider_protocol;
mod sdk_release;
pub mod stage_program;
mod ui;

use serde_json::Value;

pub fn run_cli() -> std::process::ExitCode {
    cli::run()
}

pub fn contract_schema_json() -> Value {
    serde_json::from_str(&app::contract_schema().to_compact_string())
        .expect("checked-in contract schema must be valid serde JSON")
}

pub fn mental_model_catalog_json() -> Value {
    serde_json::from_str(&app::mental_model_catalog().to_compact_string())
        .expect("mental model catalog must be valid serde JSON")
}

pub use provider_fit::validate_provider_request_fit;

pub fn compile_prompt(
    value: &Value,
    options: &prompt_profile::PromptOptions,
) -> Result<(String, prompt_profile::RenderingMetadata), Vec<String>> {
    let envelope = serde_json::json!({"contract": value, "promptOptions": options});
    let outcome = app::compile_text(&envelope.to_string());
    if !outcome.is_valid() {
        return Err(outcome
            .diagnostics
            .iter()
            .map(|item| format!("{} {}: {}", item.code, item.path, item.message))
            .collect());
    }
    let metadata: Value = serde_json::from_str(&outcome.metadata.to_compact_string())
        .map_err(|error| vec![error.to_string()])?;
    let rendering = serde_json::from_value(metadata["rendering"].clone())
        .map_err(|error| vec![format!("invalid rendering metadata: {error}")])?;
    let prompt = outcome
        .prompt
        .ok_or_else(|| vec!["valid compilation lacks prompt".to_owned()])?;
    Ok((prompt, rendering))
}

pub fn validate_and_compile_contract_value(value: &Value) -> Result<String, Vec<String>> {
    let input = serde_json::to_string(value)
        .map_err(|error| vec![format!("contract serialization failed: {error}")])?;
    let outcome = app::compile_text(&input);
    if outcome.is_valid() {
        return outcome
            .prompt
            .ok_or_else(|| vec!["valid compilation outcome is missing a prompt".to_owned()]);
    }
    Err(outcome
        .diagnostics
        .iter()
        .map(|item| format!("{} {}: {}", item.code, item.path, item.message))
        .collect())
}
