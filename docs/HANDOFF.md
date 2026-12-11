# Handoff note — PR 1

## What it is

A bounded structured note for interrupted work. A successor reads this
note first, then verifies it against the repository. The note is not
ground truth.

## Fields

Deterministic, filled from logs:
- changed_files, 1 to 5 files
- validation_cmd, optional
- validation_evidence, required when state is needs_completion
- state: needs_completion, already_solved, existing_behavior_broken

Model-filled, plain strings, max 600 characters each:
- uncertainty, with what would resolve it
- next_action, one concrete step

## Rendered form

Anti-trust line first, then five human fields:
Situation, Done, Remaining, Uncertainty, Next decision.
Then the deterministic block. Total render must stay under 10,000
characters. No raw trace. Raw trace was 87k characters median in
Handoff Debt and is unbounded.

## Integration

This branch wires the note into the compiler:

1. `src/handoff.rs` is the module. `src/lib.rs` declares
   `mod handoff;`.
2. `ContractRequest` in `src/contract.rs` carries
   `handoff: Option<Handoff>`. `from_json` takes it with
   `handoff::take_optional_handoff(&mut fields)`; `to_json`
   includes it only when present. Contracts without it still
   compile.
3. `render_contract` in `src/contract/render.rs` appends the
   note after `## Done`. If rendering fails (note over 10,000
   characters), it appends an explicit "Handoff note omitted"
   line instead of dropping the note silently.
4. `schemas/contract.schema.json` gains the optional `handoff`
   property, inlined from `schemas/handoff.schema.json`.
   The standalone schema file is kept as the field definition.
   `schemas/compilation-input.schema.json` still duplicates the
   contract inline and does not yet list `handoff`; see PR.md.
5. `examples/handoff-queue-repair.json` is a passing fixture.
6. Run `scripts/verify.sh`. No cargo toolchain is needed to
   review the Python mirror in `scripts/validate-handoff.py`.

## Evidence

KC & Budathoki, Handoff Debt, arXiv:2606.02875, 1 Jun 2026,
v2 30 Aug 2026. Structured notes cut median agent events
20-44% and prompt tokens 57-60% vs repo-only takeover.
Solved-rate gains were smaller and model-dependent.
