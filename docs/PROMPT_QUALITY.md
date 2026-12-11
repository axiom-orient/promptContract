# Prompt quality

## What is being evaluated

Keep four distinct questions separate: canonical contract validity, deterministic
rendering fidelity, provider generation quality, and downstream target-model task
success. A static check or synthetic provider cannot prove the latter two.

The current output has Goal, Target strategy, Case focus (Astra/Sol/5.5) or
Observable workflow (GPT-4.1), Context, Guidance and Done. It preserves classification
evidence, selected mental-model lens/decision, named targets, exact commands,
authority, failure/recovery and acceptance evidence. Zero to five canonical
mental models are valid; no framework is mandatory. Length is not a quality score.

## Available gates

```bash
scripts/verify-static.sh
node --test scripts/ui_profile_test.cjs
cargo test --locked --all-targets
cargo build --release --locked --bins
python3 scripts/verify_prompt_profiles.py --binary target/release/prompt-contract
python3 scripts/prompt_quality_eval.py --deterministic target/release/prompt-contract
```

The profile verifier checks 17 cases across three target types. With
`--binary PATH` it runs the compiler twice per combination and checks
repeatability, rendering metadata, evidence and authority preservation. It
rejects unavailable binaries and invalid compiler output. A run without a
binary reports static integrity and marks the runtime matrix `NOT_RUN`.
The Node tests execute actual UI functions with a minimal DOM; they are unit tests,
not visual/browser/provider qualification.

`prompt_quality_eval.py` checks recorded response content. Provider metadata and
usage fields are not independent authentication proof. Historical August receipts
are immutable historical evidence, not a current live run. The fixture provider
is transport evidence only.

## Model-specific outcome qualification

All current profiles are `NOT_LIVE_EVALUATED`. To qualify a candidate, run held-out
representative tasks on the exact consumer model with a fixed harness, authorized
tools and comparable budgets. Separate profile-only changes from a different
provider-generated contract. Compare task success, authority violations, actual
artifact/test evidence, cost and latency. Check normal, missing-context, failure,
cancellation and sensitive-approval cases. Include concrete negative cases where
review must not edit and unavailable tools must not be fabricated.

Use code/schema/runtime checks as primary graders where possible. Blind and
calibrate human/LLM assessments for subjective cases. Prompt length, shared
keywords, template completeness and a model's self-reported score cannot establish
quality. Source-backed recommendations are hypotheses until these outcome tests
support them. Do not promote a profile based on fixture scores.

Separate research: [frontier](RESEARCH_FRONTIER_20260905.md), [default](RESEARCH_DEFAULT_20260905.md),
[previous](RESEARCH_PREVIOUS_20260905.md). Source manifests record access
date separately from publication date. The agent-stage runner looks up the selected SDK release at request time. Target recipes are promoted manually.

## Rust prompt experiment

prompt-contract experiment compare compares control and challenger with the
same model, harness, evaluator, and explicit train/validation/test rows.
The input contract is schemas/prompt-experiment.schema.json.

prompt-contract experiment fragments analyzes a ranked prompt corpus. It
normalizes prompt lines, reports support in the top set, score lift, and
hard-gate rates, and labels common lines as ablation_required unless evidence
supports retaining them.

prompt-contract experiment propose creates a non-promoted challenger from
retained fragment candidates. It never treats frequency as causal evidence and
records that leave-one-out and insertion A/B validation are required. The
corpus contract is schemas/prompt-fragment-corpus.schema.json.

    target/release/prompt-contract experiment compare examples/quality/prompt-experiment.json
    target/release/prompt-contract experiment fragments examples/quality/prompt-fragments.json
    target/release/prompt-contract experiment propose examples/quality/prompt-fragments.json

Hard-gate failures override scores. An LLM evaluator requires calibration
evidence and blind forward/reverse votes; order-dependent judgments stop as
needs_review. The receipt reports test-set wins/losses/ties, an exact sign test,
and a Wilson interval. Promotion remains manual.
