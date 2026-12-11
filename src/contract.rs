mod common;

use crate::json::{
    DecodeError, JsonValue, into_object, take_required, take_string, take_string_array,
};
use crate::provenance::Provenance;
use crate::outcome::{COMPILER_ID, CompilationOutcome, Diagnostic};
use common::{PromptLanguage, finish_object, take_language, take_object_array};

const MAX_INPUT_ARTIFACTS: usize = 8;
const MAX_LIST_ITEMS: usize = 5;
const MAX_MENTAL_MODELS: usize = crate::mental_models::MAX_SELECTED;
const MAX_MENTAL_MODEL_TEXT_CHARS: usize = 600;

mod render;
#[path = "contract/validate.rs"]
mod validate;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LifecycleGate {
    Orient,
    Discover,
    Define,
    Design,
    Plan,
    Build,
    Verify,
    Release,
    Operate,
    Retire,
}

impl LifecycleGate {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "orient" => Ok(Self::Orient),
            "discover" => Ok(Self::Discover),
            "define" => Ok(Self::Define),
            "design" => Ok(Self::Design),
            "plan" => Ok(Self::Plan),
            "build" => Ok(Self::Build),
            "verify" => Ok(Self::Verify),
            "release" => Ok(Self::Release),
            "operate" => Ok(Self::Operate),
            "retire" => Ok(Self::Retire),
            _ => Err(DecodeError::new(
                path,
                "expected orient/discover/define/design/plan/build/verify/release/operate/retire",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Orient => "orient",
            Self::Discover => "discover",
            Self::Define => "define",
            Self::Design => "design",
            Self::Plan => "plan",
            Self::Build => "build",
            Self::Verify => "verify",
            Self::Release => "release",
            Self::Operate => "operate",
            Self::Retire => "retire",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlResponsibility {
    Planner,
    Executor,
    Judge,
}

impl ControlResponsibility {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "planner" => Ok(Self::Planner),
            "executor" => Ok(Self::Executor),
            "judge" => Ok(Self::Judge),
            _ => Err(DecodeError::new(path, "expected planner/executor/judge")),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Planner => "planner",
            Self::Executor => "executor",
            Self::Judge => "judge",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChangeMode {
    Prototyper,
    Builder,
    Sweeper,
    Grower,
    Maintainer,
}

impl ChangeMode {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "prototyper" => Ok(Self::Prototyper),
            "builder" => Ok(Self::Builder),
            "sweeper" => Ok(Self::Sweeper),
            "grower" => Ok(Self::Grower),
            "maintainer" => Ok(Self::Maintainer),
            _ => Err(DecodeError::new(
                path,
                "expected prototyper/builder/sweeper/grower/maintainer",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Prototyper => "prototyper",
            Self::Builder => "builder",
            Self::Sweeper => "sweeper",
            Self::Grower => "grower",
            Self::Maintainer => "maintainer",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RiskTier {
    R1,
    R2,
    R3,
}

impl RiskTier {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "r1" => Ok(Self::R1),
            "r2" => Ok(Self::R2),
            "r3" => Ok(Self::R3),
            _ => Err(DecodeError::new(path, "expected r1/r2/r3")),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::R1 => "r1",
            Self::R2 => "r2",
            Self::R3 => "r3",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum AuthorityLevel {
    ReadOnly,
    LocalWrite,
    ExternalSideEffect,
    DestructiveSensitive,
}

impl AuthorityLevel {
    fn parse(value: &str, path: &str) -> Result<Self, DecodeError> {
        match value {
            "read_only" => Ok(Self::ReadOnly),
            "local_write" => Ok(Self::LocalWrite),
            "external_side_effect" => Ok(Self::ExternalSideEffect),
            "destructive_sensitive" => Ok(Self::DestructiveSensitive),
            _ => Err(DecodeError::new(
                path,
                "expected read_only/local_write/external_side_effect/destructive_sensitive",
            )),
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::LocalWrite => "local_write",
            Self::ExternalSideEffect => "external_side_effect",
            Self::DestructiveSensitive => "destructive_sensitive",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WorkClassification {
    lifecycle_gate: LifecycleGate,
    control: ControlResponsibility,
    primary_mode: ChangeMode,
    risk_tier: RiskTier,
    selection_evidence: Vec<String>,
}

impl WorkClassification {
    fn from_json(value: JsonValue, path: &str) -> Result<Self, DecodeError> {
        let mut fields = into_object(value, path)?;
        let lifecycle = take_string(&mut fields, "lifecycle_gate", path)?;
        let control = take_string(&mut fields, "control", path)?;
        let primary = take_string(&mut fields, "primary_mode", path)?;
        let risk = take_string(&mut fields, "risk_tier", path)?;
        let result = Self {
            lifecycle_gate: LifecycleGate::parse(&lifecycle, &format!("{path}.lifecycle_gate"))?,
            control: ControlResponsibility::parse(&control, &format!("{path}.control"))?,
            primary_mode: ChangeMode::parse(&primary, &format!("{path}.primary_mode"))?,
            risk_tier: RiskTier::parse(&risk, &format!("{path}.risk_tier"))?,
            selection_evidence: take_string_array(&mut fields, "selection_evidence", path)?,
        };
        finish_object(fields, path)?;
        Ok(result)
    }

    fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("control", JsonValue::from(self.control.as_str())),
            (
                "lifecycle_gate",
                JsonValue::from(self.lifecycle_gate.as_str()),
            ),
            ("primary_mode", JsonValue::from(self.primary_mode.as_str())),
            ("risk_tier", JsonValue::from(self.risk_tier.as_str())),
            (
                "selection_evidence",
                JsonValue::strings(&self.selection_evidence),
            ),
        ])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InputArtifact {
    path: String,
    role: String,
    required: bool,
}

impl InputArtifact {
    fn from_json(value: JsonValue, path: &str) -> Result<Self, DecodeError> {
        let mut fields = into_object(value, path)?;
        let required = take_required(&mut fields, "required", path)?;
        let required = required
            .as_bool()
            .ok_or_else(|| DecodeError::new(format!("{path}.required"), "expected boolean"))?;
        let result = Self {
            path: take_string(&mut fields, "path", path)?,
            role: take_string(&mut fields, "role", path)?,
            required,
        };
        finish_object(fields, path)?;
        Ok(result)
    }

    fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("path", JsonValue::from(self.path.clone())),
            ("required", JsonValue::from(self.required)),
            ("role", JsonValue::from(self.role.clone())),
        ])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AuthorityContract {
    maximum_level: AuthorityLevel,
    allowed_actions: Vec<String>,
    prohibited_actions: Vec<String>,
    required_approvals: Vec<String>,
}

impl AuthorityContract {
    fn from_json(value: JsonValue, path: &str) -> Result<Self, DecodeError> {
        let mut fields = into_object(value, path)?;
        let maximum = take_string(&mut fields, "maximum_level", path)?;
        let result = Self {
            maximum_level: AuthorityLevel::parse(&maximum, &format!("{path}.maximum_level"))?,
            allowed_actions: take_string_array(&mut fields, "allowed_actions", path)?,
            prohibited_actions: take_string_array(&mut fields, "prohibited_actions", path)?,
            required_approvals: take_string_array(&mut fields, "required_approvals", path)?,
        };
        finish_object(fields, path)?;
        Ok(result)
    }

    fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("allowed_actions", JsonValue::strings(&self.allowed_actions)),
            (
                "maximum_level",
                JsonValue::from(self.maximum_level.as_str()),
            ),
            (
                "prohibited_actions",
                JsonValue::strings(&self.prohibited_actions),
            ),
            (
                "required_approvals",
                JsonValue::strings(&self.required_approvals),
            ),
        ])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ArchitectureBoundary {
    name: String,
    responsibility: String,
    must_not: Vec<String>,
}

impl ArchitectureBoundary {
    fn from_json(value: JsonValue, path: &str) -> Result<Self, DecodeError> {
        let mut fields = into_object(value, path)?;
        let result = Self {
            name: take_string(&mut fields, "name", path)?,
            responsibility: take_string(&mut fields, "responsibility", path)?,
            must_not: take_string_array(&mut fields, "must_not", path)?,
        };
        finish_object(fields, path)?;
        Ok(result)
    }

    fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("must_not", JsonValue::strings(&self.must_not)),
            ("name", JsonValue::from(self.name.clone())),
            (
                "responsibility",
                JsonValue::from(self.responsibility.clone()),
            ),
        ])
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MentalModelSelection {
    id: String,
    lens: String,
    decision: String,
}

impl MentalModelSelection {
    fn from_json(value: JsonValue, path: &str) -> Result<Self, DecodeError> {
        let mut fields = into_object(value, path)?;
        let result = Self {
            id: take_string(&mut fields, "id", path)?,
            lens: take_string(&mut fields, "lens", path)?,
            decision: take_string(&mut fields, "decision", path)?,
        };
        finish_object(fields, path)?;
        Ok(result)
    }

    fn to_json(&self) -> JsonValue {
        let fields = vec![
            ("id", JsonValue::from(self.id.clone())),
            ("lens", JsonValue::from(self.lens.clone())),
            ("decision", JsonValue::from(self.decision.clone())),
        ];
        JsonValue::object(fields)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ContractRequest {
    language: PromptLanguage,
    task: String,
    classification: WorkClassification,
    mental_models: Vec<MentalModelSelection>,
    input_artifacts: Vec<InputArtifact>,
    repository_context: Vec<String>,
    source_of_truth: Vec<String>,
    scope: Vec<String>,
    non_scope: Vec<String>,
    authority: AuthorityContract,
    requirements: Vec<String>,
    constraints: Vec<String>,
    architecture_boundaries: Vec<ArchitectureBoundary>,
    deliverables: Vec<String>,
    acceptance_criteria: Vec<String>,
    work_items: Vec<String>,
    failure_scenarios: Vec<String>,
    verification: Vec<String>,
    candidate_identity: Vec<String>,
    unknowns: Vec<String>,
    response_requirements: Vec<String>,
    provenance: Option<Provenance>,
}

impl ContractRequest {
    pub(crate) fn from_json(value: JsonValue) -> Result<Self, DecodeError> {
        let path = "$";
        let mut fields = into_object(value, path)?;
        let result = Self {
            language: take_language(&mut fields, path)?,
            task: take_string(&mut fields, "task", path)?,
            classification: WorkClassification::from_json(
                take_required(&mut fields, "classification", path)?,
                "$.classification",
            )?,
            mental_models: take_object_array(
                &mut fields,
                "mental_models",
                path,
                MentalModelSelection::from_json,
            )?,
            input_artifacts: take_object_array(
                &mut fields,
                "input_artifacts",
                path,
                InputArtifact::from_json,
            )?,
            repository_context: take_string_array(&mut fields, "repository_context", path)?,
            source_of_truth: take_string_array(&mut fields, "source_of_truth", path)?,
            scope: take_string_array(&mut fields, "scope", path)?,
            non_scope: take_string_array(&mut fields, "non_scope", path)?,
            authority: AuthorityContract::from_json(
                take_required(&mut fields, "authority", path)?,
                "$.authority",
            )?,
            requirements: take_string_array(&mut fields, "requirements", path)?,
            constraints: take_string_array(&mut fields, "constraints", path)?,
            architecture_boundaries: take_object_array(
                &mut fields,
                "architecture_boundaries",
                path,
                ArchitectureBoundary::from_json,
            )?,
            deliverables: take_string_array(&mut fields, "deliverables", path)?,
            acceptance_criteria: take_string_array(&mut fields, "acceptance_criteria", path)?,
            work_items: take_string_array(&mut fields, "work_items", path)?,
            failure_scenarios: take_string_array(&mut fields, "failure_scenarios", path)?,
            verification: take_string_array(&mut fields, "verification", path)?,
            candidate_identity: take_string_array(&mut fields, "candidate_identity", path)?,
            unknowns: take_string_array(&mut fields, "unknowns", path)?,
            response_requirements: take_string_array(&mut fields, "response_requirements", path)?,
            provenance: match fields.remove("provenance") {
                None => None,
                Some(JsonValue::Null) => None,
                Some(value) => Some(Provenance::from_json(value)?),
            },
        };
        finish_object(fields, path)?;
        Ok(result)
    }

    pub(crate) fn to_json(&self) -> JsonValue {
        let mut entries: Vec<(&str, JsonValue)> = vec![
            (
                "acceptance_criteria",
                JsonValue::strings(&self.acceptance_criteria),
            ),
            (
                "architecture_boundaries",
                JsonValue::array(
                    self.architecture_boundaries
                        .iter()
                        .map(ArchitectureBoundary::to_json),
                ),
            ),
            ("authority", self.authority.to_json()),
            (
                "candidate_identity",
                JsonValue::strings(&self.candidate_identity),
            ),
            ("classification", self.classification.to_json()),
            (
                "mental_models",
                JsonValue::array(self.mental_models.iter().map(MentalModelSelection::to_json)),
            ),
            ("constraints", JsonValue::strings(&self.constraints)),
            ("deliverables", JsonValue::strings(&self.deliverables)),
            (
                "failure_scenarios",
                JsonValue::strings(&self.failure_scenarios),
            ),
            (
                "input_artifacts",
                JsonValue::array(self.input_artifacts.iter().map(InputArtifact::to_json)),
            ),
            ("language", JsonValue::from(self.language.code())),
            ("non_scope", JsonValue::strings(&self.non_scope)),
            (
                "repository_context",
                JsonValue::strings(&self.repository_context),
            ),
            ("requirements", JsonValue::strings(&self.requirements)),
            (
                "response_requirements",
                JsonValue::strings(&self.response_requirements),
            ),
            ("scope", JsonValue::strings(&self.scope)),
            ("source_of_truth", JsonValue::strings(&self.source_of_truth)),
            ("task", JsonValue::from(self.task.clone())),
            ("unknowns", JsonValue::strings(&self.unknowns)),
            ("verification", JsonValue::strings(&self.verification)),
            ("work_items", JsonValue::strings(&self.work_items)),
        ];
        if let Some(provenance) = &self.provenance {
            entries.push(("provenance", provenance.to_json()));
        }
        JsonValue::object(entries)
    }
}

pub(crate) fn compile_contract(request: &ContractRequest) -> CompilationOutcome {
    compile_contract_with_options(request, &crate::prompt_profile::PromptOptions::default())
}

fn resolved_case(
    request: &ContractRequest,
    requested: crate::prompt_profile::PromptCase,
) -> crate::prompt_profile::PromptCase {
    use crate::prompt_profile::PromptCase as C;
    if requested != C::Auto {
        return requested;
    }
    match request.classification.lifecycle_gate {
        LifecycleGate::Orient => C::RepositoryAnalysis,
        LifecycleGate::Discover => C::Research,
        LifecycleGate::Define => C::ProductDefinition,
        LifecycleGate::Design => C::Architecture,
        LifecycleGate::Plan => C::Planning,
        LifecycleGate::Build => match request.classification.primary_mode {
            ChangeMode::Sweeper => C::Refactoring,
            ChangeMode::Maintainer => C::Debugging,
            ChangeMode::Prototyper | ChangeMode::Builder | ChangeMode::Grower => C::Implementation,
        },
        LifecycleGate::Verify => C::Verification,
        LifecycleGate::Release => C::Release,
        LifecycleGate::Operate => C::Operations,
        LifecycleGate::Retire => C::Retirement,
    }
}

pub(crate) fn compile_contract_with_options(
    request: &ContractRequest,
    options: &crate::prompt_profile::PromptOptions,
) -> CompilationOutcome {
    let case = resolved_case(request, options.case);
    let agent_research = case == crate::prompt_profile::PromptCase::AgentDevelopment
        || request
            .mental_models
            .iter()
            .any(|model| model.id.trim() == "agent-native-contract");
    let mut diagnostics = validate::validate_contract_request(request);
    // Rule-of-Two gate. Human approval is recorded on the provenance
    // field itself (human_approved, default false). Only a human
    // sets it; required_approvals lists gates that must exist,
    // it is not approval.
    let has_untrusted = request
        .provenance
        .as_ref()
        .is_some_and(|provenance| !provenance.trusted);
    if has_untrusted {
        let gate = crate::provenance::check_gate(
            request.authority.maximum_level.as_str(),
            true,
            request
                .provenance
                .as_ref()
                .is_some_and(|provenance| provenance.human_approved),
        );
        if let Err(error) = gate {
            diagnostics.push(Diagnostic::error(
                crate::provenance::RULE_OF_TWO,
                error.path,
                error.message,
            ));
        }
    }
    let prompt = if !diagnostics.is_empty() {
        None
    } else {
        Some(render::render_contract(
            request,
            options,
            case,
            agent_research,
        ))
    };
    let mut rendering = crate::prompt_profile::metadata(options, case);
    if agent_research {
        rendering
            .source_ids
            .push(crate::prompt_profile::AGENT_RESEARCH_ID.to_owned());
    }
    CompilationOutcome::new(
        prompt,
        diagnostics,
        JsonValue::object([
            ("compiler", JsonValue::from(COMPILER_ID)),
            (
                "rendering",
                crate::json::parse(
                    &serde_json::to_string(&rendering).expect("rendering serialization"),
                )
                .expect("rendering JSON"),
            ),
            (
                "control",
                JsonValue::from(request.classification.control.as_str()),
            ),
            ("language", JsonValue::from(request.language.code())),
            (
                "mental_model_ids",
                JsonValue::strings(request.mental_models.iter().map(|model| model.id.as_str())),
            ),
            (
                "primary_mode",
                JsonValue::from(request.classification.primary_mode.as_str()),
            ),
            ("request", request.to_json()),
        ]),
    )
}

#[cfg(test)]
#[path = "contract/tests.rs"]
mod tests;
