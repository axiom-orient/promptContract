//! Consumer-target selection. This never selects or authorizes the contract provider.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const RESEARCHED_AS_OF: &str = "2026-09-05";
pub const AGENT_DEVELOPMENT_GUIDANCE: &str = include_str!("../research/agent-development.md");
pub(crate) const AGENT_RESEARCH_ID: &str = "AGENT-DEVELOPMENT-20261211";

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PromptTarget {
    Frontier,
    #[default]
    Default,
    Previous,
}

impl<'de> Deserialize<'de> for PromptTarget {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // A struct variant requires a map and rejects extra fields in the target.
        #[derive(Deserialize)]
        #[serde(untagged, deny_unknown_fields)]
        enum TargetInput {
            Object {
                #[serde(rename = "type")]
                kind: String,
            },
        }

        let TargetInput::Object { kind } = TargetInput::deserialize(deserializer)?;
        Self::from_kind(&kind).map_err(serde::de::Error::custom)
    }
}

impl PromptTarget {
    fn from_kind(kind: &str) -> Result<Self, String> {
        match kind {
            "frontier" => Ok(Self::Frontier),
            "default" => Ok(Self::Default),
            "previous" => Ok(Self::Previous),
            _ => Err(format!(
                "unknown prompt type {kind:?}; use frontier, default or previous"
            )),
        }
    }

    pub const fn model(self) -> &'static str {
        match self {
            Self::Frontier => "gpt-6-astra",
            Self::Default => "gpt-5.6-sol",
            Self::Previous => "gpt-4.1",
        }
    }

    pub const fn strategy(self) -> &'static str {
        match self {
            Self::Frontier => "frontier_autonomy",
            Self::Default => "lean_outcome",
            Self::Previous => "explicit_workflow",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PromptCase {
    #[default]
    Auto,
    RepositoryAnalysis,
    RepositoryComparison,
    Research,
    ProductDefinition,
    Architecture,
    Planning,
    Implementation,
    Debugging,
    Refactoring,
    Review,
    Verification,
    UiDesign,
    Release,
    Operations,
    Retirement,
    StructuredOutput,
    AgentDevelopment,
}

impl PromptCase {
    pub(crate) fn key(self) -> String {
        serde_json::to_value(self)
            .expect("case serializes")
            .as_str()
            .expect("case is a string")
            .to_owned()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PromptOptions {
    #[serde(default)]
    pub target: PromptTarget,
    #[serde(default)]
    pub case: PromptCase,
}

impl PromptOptions {
    pub fn from_flags(kind: Option<&str>, case: Option<&str>) -> Result<Self, String> {
        let target = PromptTarget::from_kind(kind.unwrap_or("default"))?;
        let case = match case {
            Some(value) => serde_json::from_value(json!(value))
                .map_err(|_| format!("unknown prompt case {value:?}; see profiles"))?,
            None => PromptCase::Auto,
        };
        Ok(Self { target, case })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RenderingMetadata {
    pub target: PromptTarget,
    pub model: String,
    pub resolved_case: PromptCase,
    pub profile_id: String,
    pub strategy: String,
    pub researched_as_of: String,
    pub source_ids: Vec<String>,
    /// This is a release qualification state, not an estimated accuracy score.
    pub qualification: String,
    /// SHA-256 of the rendered prompt bytes, when the caller supplies
    /// it. `metadata()` cannot fill it: it runs before the prompt is
    /// rendered, and this crate has no SHA-256 implementation.
    /// `crate::eval_record::EvalRecord` validates the format.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_sha256: Option<String>,
    #[serde(default = "default_mcp_protocol_version")]
    pub mcp_protocol_version: String,
    #[serde(default = "default_evaluation_level")]
    pub evaluation_level: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluation_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n_runs: Option<u32>,
}

fn default_mcp_protocol_version() -> String {
    crate::eval_record::MCP_PROTOCOL_VERSION.to_owned()
}

fn default_evaluation_level() -> String {
    "not_live_evaluated".to_owned()
}

pub(crate) fn frontier_recipe() -> Value {
    serde_json::from_str(include_str!("../prompts/frontier.json"))
        .expect("checked-in frontier recipe")
}
pub(crate) fn default_recipe() -> Value {
    serde_json::from_str(include_str!("../prompts/default.json"))
        .expect("checked-in default recipe")
}
pub(crate) fn previous_recipe() -> Value {
    serde_json::from_str(include_str!("../prompts/previous.json"))
        .expect("checked-in previous recipe")
}

pub fn catalog() -> Value {
    json!({
        "schemaVersion": 2,
        "researchedAsOf": RESEARCHED_AS_OF,
        "defaultTarget": {"type": "default"},
        "types": [
            {"type": "frontier", "model": "gpt-6-astra", "strategy": "frontier_autonomy"},
            {"type": "default", "model": "gpt-5.6-sol", "strategy": "lean_outcome"},
            {"type": "previous", "model": "gpt-4.1", "strategy": "explicit_workflow"}
        ],
        "cases": serde_json::from_str::<Value>(include_str!("../prompts/cases.json")).expect("case catalog"),
        "qualification": "NOT_LIVE_EVALUATED"
    })
}

pub(crate) fn recipe(target: PromptTarget) -> Value {
    match target {
        PromptTarget::Frontier => frontier_recipe(),
        PromptTarget::Default => default_recipe(),
        PromptTarget::Previous => previous_recipe(),
    }
}

pub(crate) fn metadata(options: &PromptOptions, resolved_case: PromptCase) -> RenderingMetadata {
    let recipe = recipe(options.target);
    RenderingMetadata {
        target: options.target,
        model: options.target.model().to_owned(),
        resolved_case,
        profile_id: recipe["profileId"].as_str().expect("profile id").to_owned(),
        strategy: options.target.strategy().to_owned(),
        researched_as_of: recipe["researchedAsOf"]
            .as_str()
            .expect("research date")
            .to_owned(),
        source_ids: recipe["sourceIds"]
            .as_array()
            .expect("sources")
            .iter()
            .map(|value| value.as_str().expect("source ID").to_owned())
            .collect(),
        qualification: "NOT_LIVE_EVALUATED".to_owned(),
        prompt_sha256: None,
        mcp_protocol_version: crate::eval_record::MCP_PROTOCOL_VERSION.to_owned(),
        evaluation_level: "not_live_evaluated".to_owned(),
        evaluation_date: None,
        n_runs: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_is_strict_and_has_one_model_per_type() {
        for value in [
            json!({"type":"frontier","model":"gpt-6-astra"}),
            json!({"type":"default","model":"gpt-5.6-sol"}),
            json!({"type":"previous","model":"gpt-4.1"}),
            json!({"type":"astra"}),
            json!({"type":"future"}),
            json!(["default"]),
            json!({}),
        ] {
            assert!(serde_json::from_value::<PromptTarget>(value).is_err());
        }
        assert!(
            serde_json::from_str::<PromptTarget>(r#"{"type":"default","type":"previous"}"#)
                .is_err()
        );
        assert_eq!(PromptOptions::default().target, PromptTarget::Default);
        assert_eq!(
            PromptOptions::from_flags(Some("frontier"), None)
                .unwrap()
                .target
                .model(),
            "gpt-6-astra"
        );
        assert_eq!(
            PromptOptions::from_flags(Some("default"), None)
                .unwrap()
                .target
                .model(),
            "gpt-5.6-sol"
        );
        assert_eq!(
            PromptOptions::from_flags(Some("previous"), None)
                .unwrap()
                .target
                .model(),
            "gpt-4.1"
        );
        assert!(PromptOptions::from_flags(None, Some("invented")).is_err());
    }

    #[test]
    fn every_case_has_three_independent_complete_recipes() {
        let f = frontier_recipe();
        let d = default_recipe();
        let p = previous_recipe();
        let cases = catalog()["cases"].as_array().unwrap().clone();
        assert_eq!(cases.len(), 17);
        assert_eq!(f["cases"].as_object().unwrap().len(), cases.len());
        assert_eq!(d["cases"].as_object().unwrap().len(), cases.len());
        assert_eq!(p["cases"].as_object().unwrap().len(), cases.len());
        for case in cases {
            let key = case["id"].as_str().unwrap();
            assert!(serde_json::from_value::<PromptCase>(json!(key)).is_ok());
            assert_ne!(f["cases"][key]["focus"], d["cases"][key]["focus"]);
            assert_eq!(p["cases"][key]["steps"].as_array().unwrap().len(), 4);
        }
    }
}
