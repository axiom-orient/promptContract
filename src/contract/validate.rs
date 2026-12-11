use std::collections::BTreeSet;

use super::common::nonempty;
use crate::mental_models::find as find_mental_model;

use super::*;

pub(super) fn validate_contract_request(request: &ContractRequest) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    validate_string("$.task", &request.task, &mut diagnostics);
    validate_list(
        "$.classification.selection_evidence",
        &request.classification.selection_evidence,
        true,
        &mut diagnostics,
    );
    validate_mental_models(request, &mut diagnostics);
    validate_input_artifacts(request, &mut diagnostics);
    validate_list(
        "$.repository_context",
        &request.repository_context,
        false,
        &mut diagnostics,
    );
    if request.input_artifacts.is_empty() && request.repository_context.is_empty() {
        diagnostics.push(Diagnostic::error(
            "CONTRACT_NO_EVIDENCE_INPUT",
            "$.input_artifacts",
            "provide at least one input artifact or one repository-context item",
        ));
    }
    for (path, values, required) in [
        (
            "$.source_of_truth",
            request.source_of_truth.as_slice(),
            true,
        ),
        ("$.scope", request.scope.as_slice(), true),
        ("$.non_scope", request.non_scope.as_slice(), false),
        ("$.requirements", request.requirements.as_slice(), true),
        ("$.constraints", request.constraints.as_slice(), false),
        ("$.deliverables", request.deliverables.as_slice(), true),
        (
            "$.acceptance_criteria",
            request.acceptance_criteria.as_slice(),
            true,
        ),
        ("$.work_items", request.work_items.as_slice(), true),
        (
            "$.failure_scenarios",
            request.failure_scenarios.as_slice(),
            true,
        ),
        ("$.verification", request.verification.as_slice(), true),
        (
            "$.candidate_identity",
            request.candidate_identity.as_slice(),
            request.classification.control != ControlResponsibility::Planner,
        ),
        ("$.unknowns", request.unknowns.as_slice(), false),
        (
            "$.response_requirements",
            request.response_requirements.as_slice(),
            true,
        ),
    ] {
        validate_list(path, values, required, &mut diagnostics);
    }
    validate_list(
        "$.authority.allowed_actions",
        &request.authority.allowed_actions,
        true,
        &mut diagnostics,
    );
    validate_list(
        "$.authority.prohibited_actions",
        &request.authority.prohibited_actions,
        true,
        &mut diagnostics,
    );
    validate_list(
        "$.authority.required_approvals",
        &request.authority.required_approvals,
        false,
        &mut diagnostics,
    );
    validate_item_count(
        "$.architecture_boundaries",
        request.architecture_boundaries.len(),
        MAX_LIST_ITEMS,
        &mut diagnostics,
    );
    for (index, boundary) in request.architecture_boundaries.iter().enumerate() {
        validate_string(
            &format!("$.architecture_boundaries[{index}].name"),
            &boundary.name,
            &mut diagnostics,
        );
        validate_string(
            &format!("$.architecture_boundaries[{index}].responsibility"),
            &boundary.responsibility,
            &mut diagnostics,
        );
        validate_list(
            &format!("$.architecture_boundaries[{index}].must_not"),
            &boundary.must_not,
            false,
            &mut diagnostics,
        );
    }
    match request.classification.control {
        ControlResponsibility::Planner
            if request.authority.maximum_level > AuthorityLevel::LocalWrite =>
        {
            diagnostics.push(Diagnostic::error(
                "CONTRACT_PLANNER_AUTHORITY",
                "$.authority.maximum_level",
                "Planner may create local planning artifacts but must not authorize external or destructive effects",
            ));
        }
        ControlResponsibility::Judge
            if request.authority.maximum_level != AuthorityLevel::ReadOnly =>
        {
            diagnostics.push(Diagnostic::error(
                "CONTRACT_JUDGE_MUTATION",
                "$.authority.maximum_level",
                "Judge must be read_only so the evaluated candidate remains frozen",
            ));
        }
        _ => {}
    }
    if request.classification.risk_tier == RiskTier::R1
        && request.authority.maximum_level > AuthorityLevel::LocalWrite
    {
        diagnostics.push(Diagnostic::error(
            "CONTRACT_RISK_AUTHORITY_MISMATCH",
            "$.authority.maximum_level",
            "R1 is local and reversible; external or destructive authority requires R2 or R3",
        ));
    }
    if request.classification.risk_tier == RiskTier::R2
        && request.authority.maximum_level == AuthorityLevel::DestructiveSensitive
    {
        diagnostics.push(Diagnostic::error(
            "CONTRACT_RISK_AUTHORITY_MISMATCH",
            "$.authority.maximum_level",
            "destructive or sensitive authority requires R3",
        ));
    }
    if request.authority.maximum_level >= AuthorityLevel::ExternalSideEffect
        && request.authority.required_approvals.is_empty()
    {
        diagnostics.push(Diagnostic::error(
            "CONTRACT_EXTERNAL_APPROVAL_REQUIRED",
            "$.authority.required_approvals",
            "external, destructive, or sensitive work requires at least one explicit approval gate",
        ));
    }
    diagnostics
}

fn validate_mental_models(request: &ContractRequest, diagnostics: &mut Vec<Diagnostic>) {
    validate_item_count(
        "$.mental_models",
        request.mental_models.len(),
        MAX_MENTAL_MODELS,
        diagnostics,
    );
    let mut ids = BTreeSet::new();
    for (index, model) in request.mental_models.iter().enumerate() {
        let base = format!("$.mental_models[{index}]");
        validate_string(&format!("{base}.id"), &model.id, diagnostics);
        validate_string(&format!("{base}.lens"), &model.lens, diagnostics);
        if model.lens.chars().count() > MAX_MENTAL_MODEL_TEXT_CHARS {
            diagnostics.push(Diagnostic::error(
                "CONTRACT_MENTAL_MODEL_LENS_TOO_LONG",
                format!("{base}.lens"),
                format!(
                    "mental-model lens exceeds the {MAX_MENTAL_MODEL_TEXT_CHARS}-character decision-question budget"
                ),
            ));
        }
        validate_string(&format!("{base}.decision"), &model.decision, diagnostics);
        if model.decision.chars().count() > MAX_MENTAL_MODEL_TEXT_CHARS {
            diagnostics.push(Diagnostic::error(
                "CONTRACT_MENTAL_MODEL_DECISION_TOO_LONG",
                format!("{base}.decision"),
                format!(
                    "mental-model decision exceeds the {MAX_MENTAL_MODEL_TEXT_CHARS}-character governed-decision budget"
                ),
            ));
        }
        if nonempty(&model.id) {
            if !ids.insert(model.id.trim().to_owned()) {
                diagnostics.push(Diagnostic::error(
                    "CONTRACT_DUPLICATE_MENTAL_MODEL",
                    format!("{base}.id"),
                    "each mental model may be selected at most once",
                ));
            } else if find_mental_model(model.id.trim()).is_none() {
                diagnostics.push(
                    Diagnostic::error(
                        "CONTRACT_UNKNOWN_MENTAL_MODEL",
                        format!("{base}.id"),
                        format!("unknown mental-model registry id {:?}", model.id.trim()),
                    )
                    .with_hint("run `prompt-contract models` and select a registered ID"),
                );
            }
        }
    }
}

fn validate_input_artifacts(request: &ContractRequest, diagnostics: &mut Vec<Diagnostic>) {
    validate_item_count(
        "$.input_artifacts",
        request.input_artifacts.len(),
        MAX_INPUT_ARTIFACTS,
        diagnostics,
    );
    let mut paths = BTreeSet::new();
    for (index, artifact) in request.input_artifacts.iter().enumerate() {
        let base = format!("$.input_artifacts[{index}]");
        validate_string(&format!("{base}.path"), &artifact.path, diagnostics);
        validate_string(&format!("{base}.role"), &artifact.role, diagnostics);
        if nonempty(&artifact.path) && !paths.insert(artifact.path.trim().to_owned()) {
            diagnostics.push(Diagnostic::error(
                "CONTRACT_DUPLICATE_INPUT_ARTIFACT",
                format!("{base}.path"),
                "input artifact path is duplicated",
            ));
        }
    }
}

fn validate_string(path: &str, value: &str, diagnostics: &mut Vec<Diagnostic>) {
    if !nonempty(value) {
        diagnostics.push(Diagnostic::error(
            "CONTRACT_EMPTY_FIELD",
            path,
            "value must not be empty",
        ));
    }
}

fn validate_list(path: &str, values: &[String], required: bool, diagnostics: &mut Vec<Diagnostic>) {
    validate_item_count(path, values.len(), MAX_LIST_ITEMS, diagnostics);
    if required && values.is_empty() {
        diagnostics.push(Diagnostic::error(
            "CONTRACT_EMPTY_LIST",
            path,
            "at least one item is required",
        ));
    }
    for (index, value) in values.iter().enumerate() {
        validate_string(&format!("{path}[{index}]"), value, diagnostics);
    }
}

fn validate_item_count(
    path: &str,
    count: usize,
    maximum: usize,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if count > maximum {
        diagnostics.push(
            Diagnostic::error(
                "CONTRACT_TOO_MANY_ITEMS",
                path,
                format!("{count} items exceed the {maximum}-item execution-contract budget"),
            )
            .with_hint("keep only decision-changing facts and group related evidence paths"),
        );
    }
}
