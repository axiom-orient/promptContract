# Model-neutral target — PR 4

## What it is

One `neutral` enum variant and renderer. No `gpt-*` string.
No new model name. No alias. Clean break in v8.

## Rule

A neutral prompt must not name a model, a provider, or a
model-specific instruction. The renderer takes the canonical
contract text and returns it unchanged, except it fails closed
when the output would contain a model name: gpt-, Claude,
Gemini, Llama, case-insensitive.

## Integration

This branch wires the neutral target into the compiler:

1. `src/neutral.rs` is the module. `src/lib.rs` declares
   `mod neutral;`.
2. `PromptTarget` in `src/prompt_profile.rs` gains the `Neutral`
   variant: `from_kind` accepts "neutral", `model()` returns
   "none", `strategy()` returns "neutral", `recipe()` reuses the
   default recipe, and `catalog()` adds the neutral type entry.
   Neutral reuses the default recipe because it has no
   model-specific recipe, and the default recipe is the lean
   outcome-first profile.
3. `src/contract/render/neutral.rs` renders the target strategy
   section with "Consumer: none. Type: neutral." using the
   default recipe's policy and case focus.
4. `compile_contract_with_options` in `src/contract.rs` checks
   the rendered prompt with `neutral::render_neutral` when the
   target is neutral. A model name anywhere in the output —
   including in the contract's own text — adds a
   `NEUTRAL_MODEL_NAME` diagnostic and produces no prompt.
5. `schemas/prompt-options.schema.json`,
   `schemas/rendering.schema.json` (target variant, model "none",
   strategy "neutral"), and the promptOptions target in
   `schemas/compilation-input.schema.json` accept "neutral".
   `schemas/target.schema.json` is kept as the enum definition.
6. `examples/neutral-target.json` is a fixture. The CLI usage
   text in `src/cli.rs` lists neutral.
7. Run `scripts/verify.sh`.

## Evidence

ICLR 2026 prompt-translation paper. ClawShiftBench,
arXiv:2611.35510, 26 Nov 2026: changing the contract alone
changes outcomes and model choices, so validate against
the target.
