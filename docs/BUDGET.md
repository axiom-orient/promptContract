# Context / token budget — PR 2

## What it is

One integer pair on the contract. `context_budget_tokens`
is the whole budget; `reserve_output_tokens` is held back for the
model's reply. The renderer counts the rendered prompt and fails
closed when it does not fit. It never truncates. It never
summarises. There is no summariser in this PR. The field is
optional in this release so existing contracts still compile;
v8 makes it required.

## Fields

- `context_budget_tokens: u32`, required, > 0. Express it as a
  fraction of the target's known window (1,050,000 for Astra/Sol),
  not as a second window table.
- `reserve_output_tokens: u32`, required, must be less than the
  budget. If the reserve eats the whole budget, the contract fails
  at decode time.

## Counting

Tokens are estimated as ceil(chars / 4). That is a documented
approximation, not a tokenizer. Do not add a tokenizer dependency
to make it exact. If the project already has one, swap the one
function `estimate_tokens` and keep the fail-closed behaviour.

## Fail-closed rule

```
available = context_budget_tokens - reserve_output_tokens
if estimate_tokens(tail) > available: fail CONTEXT_BUDGET_EXCEEDED
if estimate_tokens(rendered) > available: fail CONTEXT_BUDGET_EXCEEDED
else: return the rendered prompt unchanged
```

The tail is the most recent validation + last decision. It is
never dropped to make room. If the tail alone does not fit, fail.

On failure the caller must not fall back to a truncated or
summarised prompt. No prompt is produced at all.

## Integration

This branch wires the budget into the compiler:

1. `src/budget.rs` is the module. `src/lib.rs` declares
   `mod budget;`.
2. `ContractRequest` in `src/contract.rs` carries
   `context_budget: Option<ContextBudget>`. `from_json` takes it
   with `budget::take_optional_budget(&mut fields)`; `to_json`
   includes it only when present. `take_required_budget` stays
   in the module for the v8 change that makes the field required.
3. `compile_contract_with_options` renders, then gates the
   rendered prompt with `budget::render_checked(budget, rendered,
   tail)`, where tail is the last verification item plus the
   last governed decision. On overflow it adds a
   `CONTEXT_BUDGET_EXCEEDED` diagnostic and produces no prompt.
4. `schemas/contract.schema.json` gains the optional
   `context_budget` property, inlined from
   `schemas/budget.schema.json`.
5. `examples/budget-pass.json` is a fixture.
6. Run `scripts/verify.sh`. No cargo toolchain is needed to
   review the Python mirror in `scripts/validate-budget.py`.

## Evidence

- Anthropic, Effective context engineering for AI agents,
  29 Sep 2025. Context is a finite attention budget.
- Chroma, Context Rot, Jul 2025. Every model degraded as input
  length grew; focused 300 tokens beat full 113k histories.
- Xia et al., arXiv:2606.29718, 29 Jun 2026. Models give up long
  before exhausting the window.
- Martin & Roger, arXiv:2605.12366, 12 May 2026. Dangerous
  actions missed 2-30x more often after 800k benign tokens.
- Mittal, arXiv:2609.01660. Bounding the window can steepen
  decay — which is why this PR refuses instead of compacting.

## Fix applied on review

- `src/json.rs` has no `take_u32` helper and `JsonValue` has no
  `From<u32>`. Both are now handled inside `src/budget.rs`:
  a local `take_u32` helper parses `JsonValue::Number`, and
  `to_json` uses `JsonValue::from(u64::from(...))`.
