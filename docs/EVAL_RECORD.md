# Live-evaluation record + MCP pin — PR 5

## What it is

Three fields added to the existing RenderingMetadata, not a new
schema: prompt_sha256, mcp_protocol_version, and an evaluation
record. The evaluation level defaults to NotLiveEvaluated and is
never promoted without a live run.

## Fields

- prompt_sha256, required, 64 lowercase hex characters.
  The caller supplies it from the rendered prompt bytes.
  This module does not compute the hash.
- mcp_protocol_version, required, constant "2026-07-28".
  Any other version fails.
- evaluation_level, optional, default not_live_evaluated.
  Values: not_live_evaluated, synthetic, live.
- evaluation_date, optional, YYYY-MM-DD.
- n_runs, optional, integer >= 0.

## Live-eval protocol

Same model, same harness, same evaluator. Hard-gate failures
override scores. Frequency is not causal evidence. Sign test +
Wilson interval. Promotion is manual.

## Integration

This branch wires the record into the compiler:

1. `src/eval_record.rs` is the module. `src/lib.rs` declares
   `mod eval_record;`.
2. `RenderingMetadata` in `src/prompt_profile.rs` gains five
   fields with serde defaults, so existing metadata still
   deserialises: `prompt_sha256: Option<String>`,
   `mcp_protocol_version: String` (default "2026-07-28"),
   `evaluation_level: String` (default "not_live_evaluated"),
   `evaluation_date: Option<String>`, `n_runs: Option<u32>`.
   `metadata()` fills the MCP pin and the default level, and
   leaves the rest empty. `prompt_sha256` stays `None` here:
   `metadata()` runs before the prompt is rendered, and this
   crate has no SHA-256 implementation and adds no hash
   dependency in this PR. The caller that holds the rendered
   prompt bytes supplies the hash; `EvalRecord::from_json`
   validates its format (64 lowercase hex characters).
3. `schemas/rendering.schema.json` and the inline rendering
   object in `schemas/draft-response.schema.json` gain the same
   five optional properties. `schemas/eval_record.schema.json`
   is kept as the field definition.
4. `examples/eval-record.json` is a fixture.
5. Run `scripts/verify.sh`.

## Evidence

PULSE, arXiv:2510.09801. Yao et al, arXiv:2609.00296.
MCP protocol revision 2026-07-28, official blog.
