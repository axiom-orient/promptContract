use serde_json::Value;

use crate::provider_protocol::{
    ConversationRole, MentalModelPreference, PermissionPreference, ProviderRequest,
    validate_provider_authority_fit,
};
use crate::stage_program;

const MAX_INLINE_EXECUTABLE_COMMAND_CHARS: usize = 512;

const LIFECYCLE_CATEGORIES: &[(&str, &[&str])] = &[
    (
        "failure/error",
        &["failure", "failed", "fail", "error", "실패", "오류", "에러"],
    ),
    (
        "timeout",
        &[
            "timeout",
            "timed out",
            "times out",
            "time-out",
            "타임아웃",
            "시간 초과",
        ],
    ),
    ("restart", &["restart", "restarted", "재시작"]),
    ("recovery", &["recovery", "recover", "recovered", "복구"]),
];
const KOREAN_CONFIDENCE_LABELS: &[&str] = &["사실", "추론", "미확인"];
const ENGLISH_CONFIDENCE_LABELS: &[&str] = &["fact", "inference", "unknown"];
const FAILURE_REJECTION_TERMS: &[&str] = &["reject", "refuse", "denied", "거부", "거절"];

/// Validate provider output against every request-level semantic constraint.
/// This belongs outside any one provider so replacements cannot silently change
/// the meaning of settings or stage context.
pub fn validate_provider_request_fit(
    contract: &Value,
    request: &ProviderRequest,
) -> Result<(), String> {
    let mut errors = Vec::new();
    if let Err(error) = validate_provider_authority_fit(contract, request) {
        errors.push(error);
    }

    let user_text = request
        .conversation
        .iter()
        .filter(|message| message.role == ConversationRole::User)
        .map(|message| message.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();

    if let Some(stage) = stage_program::stage_for_request(request)?
        && let Err(error) = stage.validate_contract(contract)
    {
        errors.push(error);
    }

    if let Some(models) = contract.get("mental_models").and_then(Value::as_array) {
        if request.settings.mental_models == MentalModelPreference::Off && !models.is_empty() {
            errors.push(
                "mental_models must be empty because settings.mentalModels is `off`".to_owned(),
            );
        }
        for (index, model) in models.iter().enumerate() {
            if !model
                .get("decision")
                .and_then(Value::as_str)
                .is_some_and(|decision| !decision.trim().is_empty())
            {
                errors.push(format!(
                    "mental_models[{index}].decision is required for a provider-generated contract; add one concise governed decision or remove that non-decision-relevant model"
                ));
            }
        }
    }

    let authority = contract
        .pointer("/authority/maximum_level")
        .and_then(Value::as_str);
    match request.settings.permission {
        PermissionPreference::ReadOnly if authority != Some("read_only") => errors.push(
            "authority.maximum_level must be `read_only` because settings.permission is `read_only`"
                .to_owned(),
        ),
        PermissionPreference::LocalWrite
            if !matches!(authority, Some("read_only" | "local_write")) => errors.push(
            "authority.maximum_level must not exceed `local_write` because settings.permission is `local_write`"
                .to_owned(),
        ),
        PermissionPreference::ExternalSideEffect
            if authority != Some("external_side_effect") => errors.push(
            "authority.maximum_level must be `external_side_effect` because settings.permission explicitly authorizes that bounded external level"
                .to_owned(),
        ),
        _ => {}
    }

    let workspace_is_required_input = contract
        .get("input_artifacts")
        .and_then(Value::as_array)
        .is_some_and(|artifacts| {
            artifacts.iter().any(|artifact| {
                artifact.get("path").and_then(Value::as_str)
                    == Some(request.settings.workspace.as_str())
                    && artifact.get("required").and_then(Value::as_bool) == Some(true)
            })
        });
    if !workspace_is_required_input {
        errors.push(format!(
            "input_artifacts must include settings.workspace `{}` exactly as a required artifact",
            request.settings.workspace
        ));
    }

    let verification = contract_string_items(contract, "verification");
    let commands = user_inline_executable_commands(request);
    for command in &commands {
        if !verification.iter().any(|item| item.contains(command)) {
            errors.push(format!(
                "verification must include the exact user-supplied command `{command}` verbatim; do not move it only to acceptance criteria or replace it with a deictic reference"
            ));
        }
    }
    let requests_observations = contains_any(
        &user_text,
        &[
            "관찰 결과",
            "실행 결과",
            "테스트 결과",
            "실행 로그",
            "observed results",
            "observed output",
            "test results",
            "runtime logs",
        ],
    );
    let sources = contract_string_items(contract, "source_of_truth");
    if request.settings.prompt_options.case == crate::prompt_profile::PromptCase::AgentDevelopment {
        let references = request
            .conversation
            .iter()
            .filter(|message| message.role == ConversationRole::User)
            .flat_map(|message| message.content.lines())
            .filter_map(|line| line.strip_prefix("SDK release reference: "))
            .filter(|reference| !reference.is_empty());
        for reference in references {
            if !sources.iter().any(|source| source.contains(reference)) {
                errors.push(format!("source_of_truth must preserve the requested SDK release reference verbatim: {reference}"));
            }
        }
    }
    let evidence = sources.join("\n").to_lowercase();
    if !commands.is_empty()
        && requests_observations
        && !contains_any(
            &evidence,
            &[
                "실행",
                "테스트",
                "로그",
                "관찰",
                "runtime",
                "test",
                "log",
                "observation",
                "command output",
                "build output",
            ],
        )
    {
        errors.push(
            "source_of_truth must identify the requested execution observations, such as test output or runtime logs"
                .to_owned(),
        );
    }

    let contract_text = contract.to_string().to_lowercase();
    let provider_runtime_leaks = [
        "current filesystem is read-only",
        "current environment is read-only",
        "현재 파일시스템은 읽기 전용",
        "현재 환경은 읽기 전용",
    ];
    if !contains_any(&user_text, &provider_runtime_leaks)
        && contains_any(&contract_text, &provider_runtime_leaks)
    {
        errors.push(
            "contract must not copy the adapter's read-only interpretation runtime into the executing task; derive execution authority only from request settings and user intent"
                .to_owned(),
        );
    }
    let failure_scenarios = contract_string_items(contract, "failure_scenarios")
        .join("\n")
        .to_lowercase();
    let lifecycle_request = user_text
        .split_whitespace()
        .filter(|word| {
            let token = word.trim_start_matches(['`', '\'', '"', '(', '[']);
            !token.starts_with('/') && !token.starts_with("./") && !token.starts_with("../")
        })
        .collect::<Vec<_>>()
        .join(" ");
    for (category, synonyms) in LIFECYCLE_CATEGORIES {
        let describes_behavior = contains_any(&failure_scenarios, synonyms)
            || (*category == "failure/error"
                && contains_any(&failure_scenarios, FAILURE_REJECTION_TERMS));
        if contains_any(&lifecycle_request, synonyms) && !describes_behavior {
            errors.push(format!(
                "failure_scenarios must explicitly include the user-requested {category} behavior; verification alone is insufficient"
            ));
        }
    }

    let response_requirements = contract_string_items(contract, "response_requirements")
        .join("\n")
        .to_lowercase();
    for (language, labels) in [
        ("Korean", KOREAN_CONFIDENCE_LABELS),
        ("English", ENGLISH_CONFIDENCE_LABELS),
    ] {
        if contains_all_exact_terms(&user_text, labels) {
            let missing = labels
                .iter()
                .filter(|label| !contains_exact_term(&response_requirements, label))
                .map(|label| format!("`{label}`"))
                .collect::<Vec<_>>();
            if !missing.is_empty() {
                errors.push(format!(
                    "response_requirements must include every exact {language} confidence label explicitly requested by the user; missing {}; preserve the full trio in that field",
                    missing.join(", ")
                ));
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "provider-generated contract does not fit the user request: {}",
            errors.join("; ")
        ))
    }
}

fn contract_string_items<'a>(contract: &'a Value, field: &str) -> Vec<&'a str> {
    contract
        .get(field)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

fn user_inline_executable_commands(request: &ProviderRequest) -> Vec<String> {
    let mut commands = Vec::new();
    for message in request
        .conversation
        .iter()
        .filter(|message| message.role == ConversationRole::User)
    {
        for span in inline_code_spans(&message.content) {
            let command = span.trim();
            if command.chars().count() <= MAX_INLINE_EXECUTABLE_COMMAND_CHARS
                && is_command_like(command)
                && !commands.iter().any(|existing| existing == command)
            {
                commands.push(command.to_owned());
            }
        }
        for command in fenced_executable_commands(&message.content) {
            if !commands.iter().any(|existing| existing == &command) {
                commands.push(command);
            }
        }
    }
    commands
}

fn fenced_executable_commands(text: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let mut remaining = text;
    while let Some(start) = remaining.find("```") {
        remaining = &remaining[start + 3..];
        let Some(end) = remaining.find("```") else {
            break;
        };
        let block = &remaining[..end];
        let mut lines = block.lines();
        let first = lines.next().unwrap_or_default().trim();
        let candidates = if matches!(first, "bash" | "sh" | "zsh" | "shell" | "console") {
            lines.collect::<Vec<_>>()
        } else {
            block.lines().collect::<Vec<_>>()
        };
        for line in candidates {
            let command = line.trim();
            if !command.is_empty()
                && !command.starts_with('#')
                && command.chars().count() <= MAX_INLINE_EXECUTABLE_COMMAND_CHARS
                && is_command_like(command)
            {
                commands.push(command.to_owned());
            }
        }
        remaining = &remaining[end + 3..];
    }
    commands
}

fn inline_code_spans(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut cursor = 0;
    while let Some(relative_start) = text[cursor..].find('`') {
        let start = cursor + relative_start;
        if !is_single_backtick(bytes, start) {
            cursor = start + 1;
            continue;
        }
        let content_start = start + 1;
        let mut closing_cursor = content_start;
        let end = loop {
            let Some(relative_end) = text[closing_cursor..].find('`') else {
                return spans;
            };
            let candidate = closing_cursor + relative_end;
            if is_single_backtick(bytes, candidate) {
                break candidate;
            }
            closing_cursor = candidate + 1;
        };
        spans.push(&text[content_start..end]);
        cursor = end + 1;
    }
    spans
}

fn is_single_backtick(bytes: &[u8], index: usize) -> bool {
    bytes.get(index) == Some(&b'`')
        && index.checked_sub(1).and_then(|before| bytes.get(before)) != Some(&b'`')
        && bytes.get(index + 1) != Some(&b'`')
}

fn is_command_like(value: &str) -> bool {
    let Some(executable) = value.split_whitespace().next() else {
        return false;
    };
    matches!(
        executable,
        "cargo"
            | "npm"
            | "npx"
            | "pnpm"
            | "yarn"
            | "bun"
            | "go"
            | "python"
            | "python3"
            | "pytest"
            | "bash"
            | "sh"
            | "make"
            | "cmake"
            | "mvn"
            | "gradle"
            | "./gradlew"
            | "swift"
            | "xcodebuild"
            | "dotnet"
            | "node"
            | "deno"
            | "git"
            | "uv"
    ) || executable.starts_with('/')
        || executable.starts_with("../")
        || executable.starts_with("scripts/")
        || executable.starts_with("./scripts/")
        || value
            .split_whitespace()
            .nth(1)
            .is_some_and(|argument| argument.starts_with('-'))
}

fn contains_any(value: &str, synonyms: &[&str]) -> bool {
    synonyms.iter().any(|synonym| value.contains(synonym))
}

fn contains_all_exact_terms(value: &str, terms: &[&str]) -> bool {
    terms.iter().all(|term| contains_exact_term(value, term))
}

fn contains_exact_term(value: &str, term: &str) -> bool {
    if !term.is_ascii() {
        return value.contains(term);
    }
    value.match_indices(term).any(|(start, matched)| {
        let before = value[..start].chars().next_back();
        let after = value[start + matched.len()..].chars().next();
        !before.is_some_and(|character| character.is_ascii_alphanumeric() || character == '_')
            && !after.is_some_and(|character| character.is_ascii_alphanumeric() || character == '_')
    })
}
