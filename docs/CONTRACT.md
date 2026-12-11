# Development Work Contract

## Purpose

A generated prompt completes one clearly scoped development problem with observable evidence. It is not a persona, permanent system instruction, multi-role simulation, or substitute for authorization.

The provider may interpret natural language, but every returned contract must pass the same local typed decoder and invariants as a manually supplied contract.

## Required semantics

A contract identifies:

- one task and observable end state
- lifecycle gate
- one control responsibility: Planner, Executor, or Judge
- one primary change mode: Prototyper, Builder, Sweeper, Grower, or Maintainer
- risk and authority boundary
- scope and non-scope
- source-of-truth order
- deliverables and observable acceptance criteria
- complete work units
- failure scenarios and verification
- candidate identity, unknowns, and response requirements
- zero to five explicit Mental Models; each has a registry `id` and question `lens`, plus required governed `decision` text

Executor and Judge contracts require at least one `candidate_identity` item.
Name the working tree or artifact the task will change or evaluate. A Planner
can leave the list empty.

The renderer omits responsibilities that are not needed but does not delete authority, completion evidence, or failure semantics merely to shorten output.
It also preserves repository context, artifact role/requiredness, compact
lifecycle/control/mode/risk classification, deliverables, candidate identity,
and exact verification strings when those fields are present.

## Provider question rule

A provider asks one question only when the answer changes one of:

- target
- observable success
- authority
- growth metric
- resolution of conflicting requirements

Missing information that can remain an explicit unknown or be verified during execution is not a blocker. Suggested answers are optional and bounded.

## Explicit development work

The stage catalog defines when to start each work type, its outcome and evidence,
and the conditions for a handoff. A staged provider draft requires the current
canonical context, its exact requirement in the contract, and one or two
task-relevant Mental Models. Verification uses read-only judge authority.
Release requires structured external-effect permission before provider
invocation. See [development work prompts](PROMPT_PROGRAM.md).

## Defaults

Defaults are conservative and provider-independent:

- planning/review work may infer read-only authority;
- authorized local implementation may infer local write;
- external, production, destructive, sensitive, credential, privacy, security, permission, purchase, or money-moving work is never inferred as authorized;
- Mental Models may be omitted; provider-generated substantive work normally selects one or two only when a material decision exists;
- provider-selected models must include one concise evidence-backed question and the concrete choice or output it governs; a selected model without a governed decision is invalid;
- no secondary change mode is supported in the clean-break contract.

## Control responsibilities

| Control | Completion responsibility | Prohibited mixture |
|---|---|---|
| Planner | make authorized executable units with evidence and decision gates | performing unapproved changes |
| Executor | complete one approved unit and record actual verification | redefining scope or risk acceptance |
| Judge | independently issue criterion-level verdicts | repairing the candidate being judged |

## Failure contract

Generated prompts require:

```text
reproduce
→ observe exact failure
→ test a falsifiable cause
→ fix the verified cause within authority
→ rerun the same verification
→ run affected regressions
```

Silent fallback, fabricated evidence, hidden error, weakened test, and unverified completion are invalid outcomes.

## Language

The prompt structure and fixed statuses are English. The response contract may request Korean or English user-facing output while preserving code, commands, paths, identifiers, protocol names, schema fields, and exact quotations.

## Canonical schema

- `schemas/contract.schema.json`
- example: `examples/queue-repair.json`

The Rust decoder and invariants are authoritative. JSON Schema is a producer contract and is checked against maintained fixtures, but it does not replace runtime validation.

## Consumer output options

PromptOptions is outside the canonical contract. Type/case never changes authority. See [PROMPT_TARGETS.md](PROMPT_TARGETS.md) for the strict envelope, new output shape and 7.0 contract changes. Classification evidence and both mental-model lens/decision are now preserved in every target output.
