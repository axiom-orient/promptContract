//! Deterministic, evidence-first prompt experiments.
//!
//! This module owns the local experiment contract. It never promotes a prompt
//! and it never treats phrase frequency as causal evidence. A/B comparison
//! consumes recorded outcomes; fragment analysis produces candidates that must
//! be ablated and re-tested before promotion.

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

const SCHEMA_VERSION: u64 = 2;
const EPSILON: f64 = 1e-12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExperimentError(String);

impl ExperimentError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ExperimentError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for ExperimentError {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AbSpec {
    #[serde(rename = "schemaVersion")]
    schema_version: u64,
    #[serde(rename = "experimentId")]
    experiment_id: String,
    model: String,
    harness: String,
    evaluator: Evaluator,
    thresholds: Thresholds,
    candidates: BTreeMap<String, Candidate>,
    cases: Vec<AbCase>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Evaluator {
    #[serde(rename = "type")]
    kind: String,
    id: String,
    version: String,
    blind: Option<bool>,
    #[serde(rename = "calibrationEvidence")]
    calibration_evidence: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Thresholds {
    #[serde(rename = "improvementMargin")]
    improvement_margin: f64,
    #[serde(rename = "practicalEquivalence")]
    practical_equivalence: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Candidate {
    prompt: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AbCase {
    id: String,
    split: String,
    #[serde(default = "unit_weight")]
    weight: f64,
    outcomes: BTreeMap<String, Outcome>,
    #[serde(rename = "pairwiseVotes")]
    pairwise_votes: Option<PairwiseVotes>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Outcome {
    #[serde(rename = "hardGatePass")]
    hard_gate_pass: bool,
    score: f64,
    evidence: Vec<String>,
    #[serde(rename = "failureModes", default)]
    failure_modes: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PairwiseVotes {
    forward: String,
    reverse: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusSpec {
    #[serde(rename = "schemaVersion")]
    schema_version: u64,
    kind: String,
    #[serde(rename = "corpusId")]
    corpus_id: String,
    #[serde(rename = "basePrompt")]
    base_prompt: String,
    prompts: Vec<CorpusPrompt>,
    #[serde(rename = "topK")]
    top_k: usize,
    #[serde(rename = "minimumSupport")]
    minimum_support: usize,
    #[serde(rename = "minimumScoreLift")]
    minimum_score_lift: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CorpusPrompt {
    id: String,
    prompt: String,
    rank: usize,
    score: f64,
    #[serde(rename = "hardGatePass")]
    hard_gate_pass: bool,
}

#[derive(Debug, Clone)]
struct FragmentStats {
    text: String,
    normalized: String,
    support: usize,
    top_support: usize,
    score_with: f64,
    score_without: f64,
    score_lift: f64,
    gate_rate_with: f64,
    gate_rate_without: f64,
    has_without: bool,
    without_support: usize,
}

fn unit_weight() -> f64 {
    1.0
}

fn require_text(value: &str, path: &str) -> Result<(), ExperimentError> {
    if value.trim().is_empty() {
        return Err(ExperimentError::new(format!(
            "{path} must be non-empty text"
        )));
    }
    Ok(())
}

fn require_finite_unit(value: f64, path: &str) -> Result<(), ExperimentError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(ExperimentError::new(format!(
            "{path} must be a finite number between 0 and 1"
        )));
    }
    Ok(())
}

fn decode<T: for<'de> Deserialize<'de>>(input: &str, kind: &str) -> Result<T, ExperimentError> {
    serde_json::from_str(input)
        .map_err(|error| ExperimentError::new(format!("{kind} JSON is invalid: {error}")))
}

fn validate_ab(spec: &AbSpec) -> Result<(), ExperimentError> {
    if spec.schema_version != SCHEMA_VERSION {
        return Err(ExperimentError::new(format!(
            "schemaVersion must be {SCHEMA_VERSION}"
        )));
    }
    require_text(&spec.experiment_id, "experimentId")?;
    require_text(&spec.model, "model")?;
    require_text(&spec.harness, "harness")?;
    if !matches!(
        spec.evaluator.kind.as_str(),
        "deterministic" | "human" | "llm"
    ) {
        return Err(ExperimentError::new(
            "evaluator.type must be deterministic, human, or llm",
        ));
    }
    require_text(&spec.evaluator.id, "evaluator.id")?;
    require_text(&spec.evaluator.version, "evaluator.version")?;
    if spec.evaluator.kind == "llm" {
        if spec.evaluator.blind != Some(true) {
            return Err(ExperimentError::new("llm evaluator must set blind=true"));
        }
        if spec
            .evaluator
            .calibration_evidence
            .as_ref()
            .is_none_or(Vec::is_empty)
        {
            return Err(ExperimentError::new(
                "llm evaluator requires calibrationEvidence",
            ));
        }
    }
    require_finite_unit(
        spec.thresholds.improvement_margin,
        "thresholds.improvementMargin",
    )?;
    require_finite_unit(
        spec.thresholds.practical_equivalence,
        "thresholds.practicalEquivalence",
    )?;
    if spec.thresholds.improvement_margin <= spec.thresholds.practical_equivalence {
        return Err(ExperimentError::new(
            "improvementMargin must exceed practicalEquivalence",
        ));
    }
    if spec.candidates.len() != 2
        || !spec.candidates.contains_key("control")
        || !spec.candidates.contains_key("challenger")
    {
        return Err(ExperimentError::new(
            "candidates must contain exactly control and challenger",
        ));
    }
    for (name, candidate) in &spec.candidates {
        require_text(&candidate.prompt, &format!("candidates.{name}.prompt"))?;
    }
    if spec.cases.len() < 9 {
        return Err(ExperimentError::new(
            "cases must contain at least nine rows: three train, three validation, and three test",
        ));
    }
    let mut ids = BTreeSet::new();
    let mut split_counts = BTreeMap::<&str, usize>::new();
    for (index, case) in spec.cases.iter().enumerate() {
        let path = format!("cases[{index}]");
        require_text(&case.id, &format!("{path}.id"))?;
        if !ids.insert(case.id.as_str()) {
            return Err(ExperimentError::new(format!(
                "duplicate case id: {}",
                case.id
            )));
        }
        if !matches!(case.split.as_str(), "train" | "validation" | "test") {
            return Err(ExperimentError::new(format!(
                "{path}.split must be train, validation, or test"
            )));
        }
        if !case.weight.is_finite() || case.weight <= 0.0 {
            return Err(ExperimentError::new(format!(
                "{path}.weight must be a positive finite number"
            )));
        }
        if case.outcomes.len() != 2
            || !case.outcomes.contains_key("control")
            || !case.outcomes.contains_key("challenger")
        {
            return Err(ExperimentError::new(format!(
                "{path}.outcomes must contain exactly control and challenger"
            )));
        }
        for (candidate, outcome) in &case.outcomes {
            require_finite_unit(outcome.score, &format!("{path}.outcomes.{candidate}.score"))?;
            if outcome.evidence.is_empty()
                || outcome.evidence.iter().any(|item| item.trim().is_empty())
            {
                return Err(ExperimentError::new(format!(
                    "{path}.outcomes.{candidate}.evidence must contain non-empty evidence"
                )));
            }
        }
        if let Some(votes) = &case.pairwise_votes {
            for (name, vote) in [("forward", &votes.forward), ("reverse", &votes.reverse)] {
                if !matches!(vote.as_str(), "control" | "challenger" | "tie") {
                    return Err(ExperimentError::new(format!(
                        "{path}.pairwiseVotes.{name} is invalid"
                    )));
                }
            }
        }
        if spec.evaluator.kind == "llm" && case.pairwise_votes.is_none() {
            return Err(ExperimentError::new(format!(
                "{path}.pairwiseVotes is required for llm evaluator"
            )));
        }
        *split_counts.entry(case.split.as_str()).or_default() += 1;
    }
    for split in ["train", "validation", "test"] {
        if split_counts.get(split).copied().unwrap_or_default() < 3 {
            return Err(ExperimentError::new(format!(
                "cases must contain at least three {split} rows"
            )));
        }
    }
    Ok(())
}

fn weighted_score(cases: &[&AbCase], candidate: &str) -> f64 {
    let total_weight: f64 = cases.iter().map(|case| case.weight).sum();
    cases
        .iter()
        .map(|case| case.outcomes[candidate].score * case.weight)
        .sum::<f64>()
        / total_weight
}

fn hard_failures(cases: &[&AbCase], candidate: &str) -> Vec<String> {
    cases
        .iter()
        .filter(|case| !case.outcomes[candidate].hard_gate_pass)
        .map(|case| case.id.clone())
        .collect()
}

fn failure_counts(cases: &[&AbCase], candidate: &str) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for case in cases {
        for failure in &case.outcomes[candidate].failure_modes {
            *counts.entry(failure.clone()).or_default() += 1;
        }
    }
    counts
}

fn sign_test_p_value(wins: usize, losses: usize) -> Option<f64> {
    let observations = wins + losses;
    if observations == 0 {
        return None;
    }
    let lower = wins.min(losses);
    let mut probability = 0.0;
    let mut combination = 1.0;
    for k in 0..=lower {
        if k > 0 {
            combination *= (observations - k + 1) as f64 / k as f64;
        }
        probability += combination;
    }
    Some((2.0 * probability / 2_f64.powi(observations as i32)).min(1.0))
}

fn wilson_interval(wins: usize, losses: usize) -> Option<[f64; 2]> {
    let observations = (wins + losses) as f64;
    if observations == 0.0 {
        return None;
    }
    let proportion = wins as f64 / observations;
    let z = 1.959_963_984_540_054;
    let denominator = 1.0 + z * z / observations;
    let centre = (proportion + z * z / (2.0 * observations)) / denominator;
    let spread = z
        * ((proportion * (1.0 - proportion) / observations
            + z * z / (4.0 * observations * observations))
            .sqrt())
        / denominator;
    Some([(centre - spread).max(0.0), (centre + spread).min(1.0)])
}

fn compare_spec(spec: &AbSpec) -> Value {
    let all: Vec<&AbCase> = spec.cases.iter().collect();
    let test: Vec<&AbCase> = spec
        .cases
        .iter()
        .filter(|case| case.split == "test")
        .collect();
    let mut inconsistent = Vec::new();
    let mut case_receipts = Vec::new();
    for case in &all {
        let control = &case.outcomes["control"];
        let challenger = &case.outcomes["challenger"];
        let delta = challenger.score - control.score;
        let pairwise = case.pairwise_votes.as_ref().map(|votes| {
            let consistent = votes.forward == votes.reverse;
            if !consistent {
                inconsistent.push(case.id.clone());
            }
            json!({
                "forward": votes.forward,
                "reverse": votes.reverse,
                "consistent": consistent,
            })
        });
        let mut receipt = json!({
            "id": case.id,
            "split": case.split,
            "weight": case.weight,
            "scoreDelta": delta,
            "outcomes": {
                "control": outcome_json(control),
                "challenger": outcome_json(challenger),
            },
        });
        if let Some(pairwise) = pairwise {
            receipt["pairwiseVotes"] = pairwise;
        }
        case_receipts.push(receipt);
    }
    let control_score = weighted_score(&all, "control");
    let challenger_score = weighted_score(&all, "challenger");
    let delta = challenger_score - control_score;
    let test_control_score = weighted_score(&test, "control");
    let test_challenger_score = weighted_score(&test, "challenger");
    let test_delta = test_challenger_score - test_control_score;
    let test_deltas: Vec<f64> = test
        .iter()
        .map(|case| case.outcomes["challenger"].score - case.outcomes["control"].score)
        .collect();
    let test_wins = test_deltas.iter().filter(|delta| **delta > EPSILON).count();
    let test_losses = test_deltas
        .iter()
        .filter(|delta| **delta < -EPSILON)
        .count();
    let test_ties = test_deltas.len() - test_wins - test_losses;
    let challenger_failures = hard_failures(&all, "challenger");
    let control_failures = hard_failures(&all, "control");
    let verdict = if !inconsistent.is_empty() {
        "needs_review"
    } else if !challenger_failures.is_empty() {
        "keep_control"
    } else if !control_failures.is_empty()
        || test_delta > spec.thresholds.improvement_margin + EPSILON
    {
        "recommend_challenger"
    } else if test_delta < -spec.thresholds.improvement_margin - EPSILON {
        "keep_control"
    } else if test_delta.abs() <= spec.thresholds.practical_equivalence + EPSILON {
        let challenger_length = spec.candidates["challenger"].prompt.chars().count();
        let control_length = spec.candidates["control"].prompt.chars().count();
        if challenger_length < control_length {
            "recommend_challenger"
        } else {
            "keep_control"
        }
    } else {
        "needs_more_evidence"
    };
    let reasons = match verdict {
        "needs_review" => vec!["LLM pairwise votes changed when candidate order was reversed"],
        "keep_control" if !challenger_failures.is_empty() => {
            vec!["challenger failed at least one hard gate"]
        }
        "recommend_challenger" if !control_failures.is_empty() => {
            vec!["control failed at least one hard gate while challenger passed"]
        }
        "recommend_challenger" if test_delta > spec.thresholds.improvement_margin => {
            vec!["challenger exceeded the test-set improvement margin"]
        }
        "recommend_challenger" => {
            vec!["test-set outcomes were practically equivalent and challenger was shorter"]
        }
        "keep_control" if test_delta < -spec.thresholds.improvement_margin => {
            vec!["control exceeded the test-set improvement margin"]
        }
        "keep_control" => {
            vec!["test-set outcomes were practically equivalent and control was not longer"]
        }
        _ => vec!["test-set score difference needs more representative evidence"],
    };
    json!({
        "format": "prompt-contract-experiment-receipt/2",
        "experimentId": spec.experiment_id,
        "schemaVersion": SCHEMA_VERSION,
        "model": spec.model,
        "harness": spec.harness,
        "evaluator": evaluator_json(&spec.evaluator),
        "thresholds": {
            "improvementMargin": spec.thresholds.improvement_margin,
            "practicalEquivalence": spec.thresholds.practical_equivalence,
        },
        "candidates": {
            "control": candidate_json(&spec.candidates["control"], &all, "control"),
            "challenger": candidate_json(&spec.candidates["challenger"], &all, "challenger"),
        },
        "scoreDelta": delta,
        "testScoreDelta": test_delta,
        "testStatistics": {
            "cases": test.len(),
            "wins": test_wins,
            "losses": test_losses,
            "ties": test_ties,
            "signTestPValue": sign_test_p_value(test_wins, test_losses),
            "winRateWilson95": wilson_interval(test_wins, test_losses),
        },
        "judgeConsistency": {
            "required": spec.evaluator.kind == "llm",
            "consistent": inconsistent.is_empty(),
            "inconsistentCases": inconsistent,
        },
        "cases": case_receipts,
        "failureModes": {
            "control": failure_counts(&all, "control"),
            "challenger": failure_counts(&all, "challenger"),
        },
        "verdict": verdict,
        "recommendation": if verdict == "recommend_challenger" {
            "Manually review the receipt and ablation evidence before promotion."
        } else if verdict == "keep_control" {
            "Keep control and use recorded failure modes to design the next challenger."
        } else {
            "Do not promote; collect or resolve the missing evidence first."
        },
        "automaticPromotion": false,
        "reasons": reasons,
    })
}

fn outcome_json(outcome: &Outcome) -> Value {
    json!({
        "hardGatePass": outcome.hard_gate_pass,
        "score": outcome.score,
        "evidence": outcome.evidence,
        "failureModes": outcome.failure_modes,
    })
}

fn evaluator_json(evaluator: &Evaluator) -> Value {
    json!({
        "type": evaluator.kind,
        "id": evaluator.id,
        "version": evaluator.version,
        "blind": evaluator.blind,
        "calibrationEvidence": evaluator.calibration_evidence,
    })
}

fn candidate_json(candidate: &Candidate, cases: &[&AbCase], name: &str) -> Value {
    json!({
        "prompt": candidate.prompt,
        "characters": candidate.prompt.chars().count(),
        "hardGateFailures": hard_failures(cases, name),
    })
}

fn validate_corpus(spec: &CorpusSpec) -> Result<(), ExperimentError> {
    if spec.schema_version != SCHEMA_VERSION {
        return Err(ExperimentError::new(format!(
            "schemaVersion must be {SCHEMA_VERSION}"
        )));
    }
    if spec.kind != "corpus" {
        return Err(ExperimentError::new("kind must be corpus"));
    }
    require_text(&spec.corpus_id, "corpusId")?;
    require_text(&spec.base_prompt, "basePrompt")?;
    if spec.prompts.len() < 3 {
        return Err(ExperimentError::new(
            "prompts must contain at least three candidates",
        ));
    }
    if spec.top_k < 2 || spec.top_k > spec.prompts.len() {
        return Err(ExperimentError::new(
            "topK must be at least 2 and no greater than prompts length",
        ));
    }
    if spec.minimum_support < 2 || spec.minimum_support > spec.top_k {
        return Err(ExperimentError::new(
            "minimumSupport must be at least 2 and no greater than topK",
        ));
    }
    require_finite_unit(spec.minimum_score_lift, "minimumScoreLift")?;
    let mut ids = BTreeSet::new();
    let mut ranks = BTreeSet::new();
    for (index, prompt) in spec.prompts.iter().enumerate() {
        let path = format!("prompts[{index}]");
        require_text(&prompt.id, &format!("{path}.id"))?;
        require_text(&prompt.prompt, &format!("{path}.prompt"))?;
        if !ids.insert(prompt.id.as_str()) || !ranks.insert(prompt.rank) {
            return Err(ExperimentError::new("prompts ids and ranks must be unique"));
        }
        require_finite_unit(prompt.score, &format!("{path}.score"))?;
        if prompt.rank == 0 || prompt.rank > spec.prompts.len() {
            return Err(ExperimentError::new(format!(
                "{path}.rank must be between 1 and prompts length"
            )));
        }
    }
    Ok(())
}

fn normalize_fragment(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn prompt_fragments(prompt: &str) -> Vec<(String, String)> {
    let mut seen = BTreeSet::new();
    prompt
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter_map(|line| {
            let normalized = normalize_fragment(line);
            if normalized.len() < 3 || !seen.insert(normalized.clone()) {
                None
            } else {
                Some((line.to_owned(), normalized))
            }
        })
        .collect()
}

fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let values: Vec<f64> = values.collect();
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

fn fragment_stats(spec: &CorpusSpec) -> Vec<FragmentStats> {
    let mut fragments = BTreeMap::<String, (String, BTreeSet<String>)>::new();
    for prompt in &spec.prompts {
        for (text, normalized) in prompt_fragments(&prompt.prompt) {
            fragments
                .entry(normalized.clone())
                .or_insert_with(|| (text, BTreeSet::new()))
                .1
                .insert(prompt.id.clone());
        }
    }
    let mut ranked = spec.prompts.iter().collect::<Vec<_>>();
    ranked.sort_by_key(|prompt| prompt.rank);
    let top_ids: BTreeSet<&str> = ranked
        .iter()
        .take(spec.top_k)
        .map(|prompt| prompt.id.as_str())
        .collect();
    fragments
        .into_iter()
        .map(|(normalized, (text, support_ids))| {
            let with = spec
                .prompts
                .iter()
                .filter(|prompt| support_ids.contains(&prompt.id))
                .collect::<Vec<_>>();
            let without = spec
                .prompts
                .iter()
                .filter(|prompt| !support_ids.contains(&prompt.id))
                .collect::<Vec<_>>();
            let top_support = support_ids
                .iter()
                .filter(|id| top_ids.contains(id.as_str()))
                .count();
            let score_with = mean(with.iter().map(|prompt| prompt.score));
            let score_without = mean(without.iter().map(|prompt| prompt.score));
            FragmentStats {
                text,
                normalized,
                support: support_ids.len(),
                top_support,
                score_with,
                score_without,
                score_lift: score_with - score_without,
                gate_rate_with: mean(
                    with.iter()
                        .map(|prompt| if prompt.hard_gate_pass { 1.0 } else { 0.0 }),
                ),
                gate_rate_without: mean(
                    without
                        .iter()
                        .map(|prompt| if prompt.hard_gate_pass { 1.0 } else { 0.0 }),
                ),
                has_without: !without.is_empty(),
                without_support: without.len(),
            }
        })
        .collect()
}

fn fragment_json(
    fragment: &FragmentStats,
    top_k: usize,
    minimum_support: usize,
    minimum_lift: f64,
) -> Value {
    let top_rate = fragment.top_support as f64 / top_k as f64;
    let status = if fragment.top_support >= minimum_support
        && fragment.has_without
        && fragment.score_lift + EPSILON >= minimum_lift
        && fragment.gate_rate_with + EPSILON >= fragment.gate_rate_without
    {
        "retain_candidate"
    } else if fragment.top_support >= minimum_support {
        "ablation_required"
    } else {
        "observe"
    };
    json!({
        "text": fragment.text,
        "normalized": fragment.normalized,
        "support": fragment.support,
        "topSupport": fragment.top_support,
        "topSupportRate": top_rate,
        "scoreWith": fragment.score_with,
        "scoreWithout": fragment.score_without,
        "scoreLift": if fragment.has_without {
            json!(fragment.score_lift)
        } else {
            Value::Null
        },
        "withoutSupport": fragment.without_support,
        "hardGateRateWith": fragment.gate_rate_with,
        "hardGateRateWithout": fragment.gate_rate_without,
        "status": status,
        "causalValidation": "required: run leave-one-out and insertion A/B on held-out cases",
    })
}

fn analyze_corpus(spec: &CorpusSpec) -> Value {
    let mut fragments = fragment_stats(spec);
    fragments.sort_by(|left, right| {
        right
            .top_support
            .cmp(&left.top_support)
            .then_with(|| right.score_lift.total_cmp(&left.score_lift))
            .then_with(|| left.normalized.cmp(&right.normalized))
    });
    let all = fragments
        .iter()
        .map(|fragment| {
            fragment_json(
                fragment,
                spec.top_k,
                spec.minimum_support,
                spec.minimum_score_lift,
            )
        })
        .collect::<Vec<_>>();
    let candidates = fragments
        .iter()
        .filter(|fragment| {
            fragment.top_support >= spec.minimum_support
                && fragment.has_without
                && fragment.score_lift + EPSILON >= spec.minimum_score_lift
                && fragment.gate_rate_with + EPSILON >= fragment.gate_rate_without
        })
        .map(|fragment| {
            fragment_json(
                fragment,
                spec.top_k,
                spec.minimum_support,
                spec.minimum_score_lift,
            )
        })
        .collect::<Vec<_>>();
    json!({
        "format": "prompt-contract-fragment-receipt/1",
        "schemaVersion": SCHEMA_VERSION,
        "corpusId": spec.corpus_id,
        "basePrompt": spec.base_prompt,
        "topK": spec.top_k,
        "minimumSupport": spec.minimum_support,
        "minimumScoreLift": spec.minimum_score_lift,
        "fragments": all,
        "retainCandidates": candidates,
        "automaticPromotion": false,
    })
}

fn propose_corpus(spec: &CorpusSpec) -> Value {
    let analysis = analyze_corpus(spec);
    let mut candidates = analysis["retainCandidates"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    candidates.truncate(5);
    let mut candidate_prompt = spec.base_prompt.trim().to_owned();
    for fragment in &candidates {
        let Some(text) = fragment.get("text").and_then(Value::as_str) else {
            continue;
        };
        if !candidate_prompt.contains(text) {
            candidate_prompt.push('\n');
            candidate_prompt.push_str(text);
        }
    }
    json!({
        "format": "prompt-contract-proposal/1",
        "schemaVersion": SCHEMA_VERSION,
        "corpusId": spec.corpus_id,
        "basePrompt": spec.base_prompt,
        "candidatePrompt": candidate_prompt,
        "selectedFragments": candidates,
        "status": "not_promoted",
        "nextExperiment": {
            "method": "paired leave-one-out and insertion A/B",
            "requiredSplit": "held-out test",
            "hardGate": "reject any candidate with a new hard-gate failure",
            "reason": "correlation from top prompts is not causal evidence",
        },
        "automaticPromotion": false,
    })
}

fn pretty(value: Value) -> Result<String, ExperimentError> {
    serde_json::to_string_pretty(&value)
        .map(|text| format!("{text}\n"))
        .map_err(|error| {
            ExperimentError::new(format!("experiment receipt serialization failed: {error}"))
        })
}

pub(crate) fn compare_text(input: &str) -> Result<String, ExperimentError> {
    let spec: AbSpec = decode(input, "A/B experiment")?;
    validate_ab(&spec)?;
    pretty(compare_spec(&spec))
}

pub(crate) fn fragments_text(input: &str) -> Result<String, ExperimentError> {
    let spec: CorpusSpec = decode(input, "prompt corpus")?;
    validate_corpus(&spec)?;
    pretty(analyze_corpus(&spec))
}

pub(crate) fn propose_text(input: &str) -> Result<String, ExperimentError> {
    let spec: CorpusSpec = decode(input, "prompt corpus")?;
    validate_corpus(&spec)?;
    pretty(propose_corpus(&spec))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ab_json() -> String {
        let mut cases = Vec::new();
        for split in ["train", "validation", "test"] {
            for index in 0..3 {
                cases.push(json!({
                    "id": format!("{split}-{index}"),
                    "split": split,
                    "outcomes": {
                        "control": {"hardGatePass": true, "score": 0.70, "evidence": ["receipt"]},
                        "challenger": {"hardGatePass": true, "score": 0.80, "evidence": ["receipt"]}
                    }
                }));
            }
        }
        json!({
            "schemaVersion": SCHEMA_VERSION,
            "experimentId": "test",
            "model": "gpt-5.6-luna",
            "harness": "same bounded harness",
            "evaluator": {"type": "deterministic", "id": "tests", "version": "1"},
            "thresholds": {"improvementMargin": 0.05, "practicalEquivalence": 0.01},
            "candidates": {
                "control": {"prompt": "long control"},
                "challenger": {"prompt": "short challenger"}
            },
            "cases": cases
        })
        .to_string()
    }

    fn corpus_json() -> String {
        json!({
            "schemaVersion": SCHEMA_VERSION,
            "kind": "corpus",
            "corpusId": "test-corpus",
            "basePrompt": "Goal\nPreserve evidence.",
            "topK": 3,
            "minimumSupport": 2,
            "minimumScoreLift": 0.05,
            "prompts": [
                {"id": "p1", "prompt": "Goal\nPreserve evidence.\nAsk only material questions.", "rank": 1, "score": 0.95, "hardGatePass": true},
                {"id": "p2", "prompt": "Goal\nPreserve evidence.\nAsk only material questions.", "rank": 2, "score": 0.90, "hardGatePass": true},
                {"id": "p3", "prompt": "Goal\nPreserve evidence.\nAsk only material questions.", "rank": 3, "score": 0.88, "hardGatePass": true},
                {"id": "p4", "prompt": "Goal\nPreserve evidence.", "rank": 4, "score": 0.60, "hardGatePass": true}
            ]
        })
        .to_string()
    }

    #[test]
    fn compare_uses_test_split_and_reports_uncertainty() {
        let output: Value =
            serde_json::from_str(&compare_text(&ab_json()).expect("receipt")).unwrap();
        assert_eq!(output["verdict"], "recommend_challenger");
        assert_eq!(output["testStatistics"]["cases"], 3);
        assert!(output["testStatistics"]["signTestPValue"].is_number());
        assert!(!output["automaticPromotion"].as_bool().unwrap());
    }

    #[test]
    fn exact_improvement_boundary_is_not_promoted() {
        let mut value: Value = serde_json::from_str(&ab_json()).unwrap();
        for case in value["cases"].as_array_mut().unwrap() {
            case["outcomes"]["challenger"]["score"] = json!(0.75);
            case["outcomes"]["control"]["score"] = json!(0.70);
        }
        let output: Value =
            serde_json::from_str(&compare_text(&value.to_string()).unwrap()).unwrap();
        assert_eq!(output["verdict"], "needs_more_evidence");
    }

    #[test]
    fn reversed_llm_vote_requires_review() {
        let mut value: Value = serde_json::from_str(&ab_json()).unwrap();
        value["evaluator"] = json!({
            "type": "llm", "id": "judge", "version": "1", "blind": true,
            "calibrationEvidence": ["human-labelled set"]
        });
        for case in value["cases"].as_array_mut().unwrap() {
            case["pairwiseVotes"] = json!({"forward": "challenger", "reverse": "control"});
        }
        let output: Value =
            serde_json::from_str(&compare_text(&value.to_string()).unwrap()).unwrap();
        assert_eq!(output["verdict"], "needs_review");
    }

    #[test]
    fn fragment_analysis_marks_common_lift_as_ablation_candidate() {
        let output: Value = serde_json::from_str(&fragments_text(&corpus_json()).unwrap()).unwrap();
        let candidates = output["retainCandidates"].as_array().unwrap();
        assert!(
            candidates
                .iter()
                .any(|item| item["text"] == "Ask only material questions.")
        );
        assert!(output["automaticPromotion"].as_bool() == Some(false));
    }

    #[test]
    fn proposal_is_explicitly_not_promoted() {
        let output: Value = serde_json::from_str(&propose_text(&corpus_json()).unwrap()).unwrap();
        assert_eq!(output["status"], "not_promoted");
        assert!(
            output["candidatePrompt"]
                .as_str()
                .unwrap()
                .contains("Ask only material questions.")
        );
    }

    #[test]
    fn unknown_fields_and_missing_split_are_rejected() {
        let mut value: Value = serde_json::from_str(&ab_json()).unwrap();
        value["unexpected"] = json!(true);
        assert!(compare_text(&value.to_string()).is_err());
        let mut value: Value = serde_json::from_str(&ab_json()).unwrap();
        value["cases"][0].as_object_mut().unwrap().remove("split");
        assert!(compare_text(&value.to_string()).is_err());
    }
}
