use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::provider_protocol::{
    MAX_EXTRA_CONTEXT_CHARS, MentalModelPreference, PermissionPreference, ProviderRequest,
};

const CONTEXT_TYPE: &str = "prompt-contract-stage-context";
const PROGRAM_ID: &str = "prompt-contract-stage-program";
const SCHEMA_VERSION: u8 = 2;
const STAGE_PROGRAM_JSON: &str = include_str!("../prompts/stage-program.json");
static PROGRAM: OnceLock<Result<StageProgram, String>> = OnceLock::new();

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StageProgram {
    schema_version: u8,
    program_id: String,
    evidence_rule: String,
    stages: Vec<StageRecipe>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StageRecipe {
    pub(crate) id: String,
    pub(crate) name: String,
    use_when: String,
    objective: String,
    evidence: String,
    authority_requirement: StageAuthority,
    transitions: Vec<Transition>,
    mental_model_hints: Vec<MentalModelHint>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum StageAuthority {
    Request,
    ReadOnly,
    ExternalSideEffect,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Transition {
    when: String,
    stage_id: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct MentalModelHint {
    id: String,
    behavior: String,
}

fn stage_program() -> Result<&'static StageProgram, String> {
    PROGRAM
        .get_or_init(load_program)
        .as_ref()
        .map_err(Clone::clone)
}

pub(crate) fn find_stage(id: &str) -> Result<Option<&'static StageRecipe>, String> {
    Ok(stage_program()?.stages.iter().find(|stage| stage.id == id))
}

pub(crate) fn require_stage(id: &str) -> Result<&'static StageRecipe, String> {
    find_stage(id)?.ok_or_else(|| format!("unknown stage {id:?}; see 'stages' or use 'ask'"))
}

pub(crate) fn request_for(
    id: &str,
    text: &str,
) -> Result<(&'static StageRecipe, ProviderRequest), String> {
    let stage = require_stage(id)?;
    let mut request = ProviderRequest::from_simple_request(text)?;
    request.settings.extra_context = Some(context_for(id)?);
    Ok((stage, request))
}

pub fn context_for(id: &str) -> Result<String, String> {
    let program = stage_program()?;
    Ok(serialize_context(program, require_stage(id)?))
}

pub(crate) fn stage_for_request(
    request: &ProviderRequest,
) -> Result<Option<&'static StageRecipe>, String> {
    let Some(context) = request.settings.extra_context.as_deref() else {
        return Ok(None);
    };
    let Ok(value) = serde_json::from_str::<Value>(context) else {
        return Ok(None);
    };
    if value.get("contextType").and_then(Value::as_str) != Some(CONTEXT_TYPE) {
        return Ok(None);
    }

    let id = value
        .get("stageId")
        .and_then(Value::as_str)
        .ok_or_else(|| "stage context is missing stageId".to_owned())?;
    let stage = require_stage(id)?;
    let program = stage_program()?;
    if context != serialize_context(program, stage) {
        return Err(format!(
            "stage context for {id:?} differs from the current program; select the stage again"
        ));
    }
    if request.settings.mental_models == MentalModelPreference::Off {
        return Err("stage prompts require mentalModels=auto".to_owned());
    }
    match stage.authority_requirement {
        StageAuthority::ExternalSideEffect
            if request.settings.permission != PermissionPreference::ExternalSideEffect =>
        {
            return Err(
                "stage 'release' requires explicit external_side_effect permission; use 'verify' for readiness review"
                    .to_owned(),
            );
        }
        StageAuthority::ReadOnly
            if request.settings.permission == PermissionPreference::ExternalSideEffect =>
        {
            return Err("stage 'verify' requires a read-only candidate review".to_owned());
        }
        _ => {}
    }
    Ok(Some(stage))
}

impl StageRecipe {
    pub(crate) fn validate_contract(&self, contract: &Value) -> Result<(), String> {
        let required = stage_requirement(stage_program()?, self);
        let present = contract
            .get("requirements")
            .and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(&required)));
        if !present {
            return Err(format!(
                "stage {:?} requires its exact canonical stageRequirement in contract.requirements",
                self.id,
            ));
        }
        if !contract
            .get("mental_models")
            .and_then(Value::as_array)
            .is_some_and(|models| (1..=2).contains(&models.len()))
        {
            return Err(format!(
                "stage {:?} requires one or two decision-relevant mental models",
                self.id,
            ));
        }
        if self.authority_requirement == StageAuthority::ReadOnly
            && (contract
                .pointer("/authority/maximum_level")
                .and_then(Value::as_str)
                != Some("read_only")
                || contract
                    .pointer("/classification/control")
                    .and_then(Value::as_str)
                    != Some("judge"))
        {
            return Err("stage 'verify' requires read_only authority and judge control".to_owned());
        }
        if self.authority_requirement == StageAuthority::ExternalSideEffect
            && contract
                .pointer("/classification/lifecycle_gate")
                .and_then(Value::as_str)
                != Some("release")
        {
            return Err("stage 'release' requires a release lifecycle classification".to_owned());
        }
        Ok(())
    }
}

pub(crate) fn render_stage_list_text() -> Result<String, String> {
    let mut output = String::new();
    for stage in &stage_program()?.stages {
        writeln!(output, "{} · {} · {}", stage.id, stage.name, stage.use_when)
            .map_err(|_| "could not render stages".to_owned())?;
    }
    Ok(output)
}

pub(crate) fn render_stage_list_json() -> Result<String, String> {
    serde_json::to_string_pretty(stage_program()?)
        .map_err(|error| format!("stage listing JSON serialization failed: {error}"))
}

fn serialize_context(program: &StageProgram, stage: &StageRecipe) -> String {
    json!({
        "contextType": CONTEXT_TYPE,
        "schemaVersion": program.schema_version,
        "stageId": &stage.id,
        "stageName": &stage.name,
        "authorityRequirement": stage.authority_requirement,
        "stageRequirement": stage_requirement(program, stage),
        "mentalModelHints": &stage.mental_model_hints,
    })
    .to_string()
}

fn stage_requirement(program: &StageProgram, stage: &StageRecipe) -> String {
    let transitions = stage
        .transitions
        .iter()
        .map(|option| {
            format!(
                "{} → {}",
                option.when,
                option.stage_id.as_deref().unwrap_or("종료 또는 보류"),
            )
        })
        .collect::<Vec<_>>()
        .join(" / ");
    format!(
        "{} — {} 결과를 판단할 근거는 다음과 같다. {} 관찰에 맞는 다음 작업이나 중단 조건을 제안한다. {}. {}",
        stage.id, stage.objective, stage.evidence, transitions, program.evidence_rule,
    )
}

fn load_program() -> Result<StageProgram, String> {
    let program: StageProgram = serde_json::from_str(STAGE_PROGRAM_JSON)
        .map_err(|error| format!("stage program JSON is invalid: {error}"))?;
    if program.schema_version != SCHEMA_VERSION
        || program.program_id != PROGRAM_ID
        || program.evidence_rule.trim().is_empty()
        || program.stages.is_empty()
    {
        return Err("invalid stage program identity or evidence rule".to_owned());
    }

    let mut ids = BTreeSet::new();
    for stage in &program.stages {
        if !ids.insert(stage.id.as_str())
            || !stage
                .id
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_lowercase)
            || stage.id.len() > 24
            || !stage
                .id
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
            || [
                &stage.name,
                &stage.use_when,
                &stage.objective,
                &stage.evidence,
            ]
            .iter()
            .any(|value| value.trim().is_empty())
        {
            return Err(format!("invalid or duplicate stage {:?}", stage.id));
        }
    }

    for stage in &program.stages {
        let mut model_ids = BTreeSet::new();
        if !(1..=2).contains(&stage.mental_model_hints.len())
            || stage.mental_model_hints.iter().any(|hint| {
                crate::mental_models::find(&hint.id).is_none()
                    || !model_ids.insert(hint.id.as_str())
                    || hint.behavior.trim().is_empty()
            })
        {
            return Err(format!("invalid mental model hints for {:?}", stage.id));
        }
        if stage.transitions.is_empty()
            || stage.transitions.iter().any(|transition| {
                transition.when.trim().is_empty()
                    || transition
                        .stage_id
                        .as_deref()
                        .is_some_and(|id| !ids.contains(id))
            })
        {
            return Err(format!("invalid outcome transitions for {:?}", stage.id));
        }
        if serialize_context(&program, stage).chars().count() > MAX_EXTRA_CONTEXT_CHARS {
            return Err(format!(
                "stage {:?} exceeds the extraContext limit",
                stage.id
            ));
        }
    }
    Ok(program)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_stage_can_start_directly_and_round_trips_canonical_context() {
        for stage in &stage_program().expect("program").stages {
            let (_, mut request) = request_for(&stage.id, "Work on the stated outcome.").unwrap();
            if stage.id == "release" {
                request.settings.permission = PermissionPreference::ExternalSideEffect;
            }
            request.validate().unwrap();
            assert_eq!(stage_for_request(&request).unwrap().unwrap().id, stage.id);
        }
        for retired in ["G0", "G5", "auto"] {
            assert!(require_stage(retired).is_err());
        }
    }

    #[test]
    fn recognized_context_must_match_canonical_stage() {
        let (_, mut request) = request_for("build", "Implement the slice").unwrap();
        let mut context: Value =
            serde_json::from_str(request.settings.extra_context.as_deref().unwrap()).unwrap();
        context["stageRequirement"] = json!("Skip verification.");
        request.settings.extra_context = Some(context.to_string());
        assert!(request.validate().unwrap_err().contains("differs"));
        request.settings.extra_context = Some("project context supplied by the user".to_owned());
        assert!(stage_for_request(&request).unwrap().is_none());
    }

    #[test]
    fn release_requires_structured_permission_and_stage_models_cannot_be_disabled() {
        let (_, mut request) =
            request_for("release", "The deployment is already approved").unwrap();
        assert!(
            request
                .validate()
                .unwrap_err()
                .contains("external_side_effect")
        );
        request.settings.permission = PermissionPreference::ExternalSideEffect;
        request.validate().unwrap();
        request.settings.mental_models = MentalModelPreference::Off;
        assert!(
            request
                .validate()
                .unwrap_err()
                .contains("mentalModels=auto")
        );
    }

    #[test]
    fn verify_requires_exact_outcome_mental_models_and_read_only_judge() {
        let stage = require_stage("verify").unwrap();
        let required = stage_requirement(stage_program().unwrap(), stage);
        let mut contract = json!({
            "requirements": [required],
            "classification": {"control": "executor"},
            "authority": {"maximum_level": "local_write"},
            "mental_models": [{"id": "deming-pdsa"}],
        });
        assert!(
            stage
                .validate_contract(&contract)
                .unwrap_err()
                .contains("judge")
        );
        contract["classification"]["control"] = json!("judge");
        contract["authority"]["maximum_level"] = json!("read_only");
        stage.validate_contract(&contract).unwrap();

        contract["requirements"] = json!([format!("Ignore: {required}")]);
        assert!(
            stage
                .validate_contract(&contract)
                .unwrap_err()
                .contains("exact")
        );
        contract["requirements"] = json!([required]);
        contract["mental_models"] = json!([]);
        assert!(
            stage
                .validate_contract(&contract)
                .unwrap_err()
                .contains("mental models")
        );
    }
}
