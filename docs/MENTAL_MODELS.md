# Mental Models

Mental models are bounded **decision lenses**, not prompt decorations and not authority. The provider may select only registry-backed models; each selection must preserve both the concrete lens and the governed decision. The renderer emits that decision once.

## Registry rules

- maximum selected models is bounded by the contract;
- ID must exist in `src/mental_models.rs` and published contract schemas;
- duplicate/unknown/excess IDs fail closed;
- `lens` and `decision` are required and bounded;
- an explicitly selected development stage requires one or two models that affect its outcome;
- selecting a model never grants tools, permission, approval or an external effect;
- whole frameworks are not copied into every target prompt.

## Current registry

The registry includes the existing software/product evidence lenses plus:

### `agent-native-contract`

Source: user-supplied **Agent-Native Tool Design — 2026.09**.

Use for agent-facing tools, MCP/capability surfaces, semantic state, tool contracts, receipts, recovery and execution boundaries.

Principle:

> Expose addressable semantic state and bounded transitions, keep authority external to reasoning, and return evidence sufficient for independent verification and recovery.

Default lens:

> What state matters, what bounded transition changes it, what authority permits that change, what evidence proves the outcome, and how can the caller recover?

See [Agent-Native projection](AGENT_NATIVE_TOOL_DESIGN.md).

## Why scoped selection

The project intentionally does not prepend every mental model to every prompt. GPT-5.6's current guidance favors lean prompts and relevant tool/context exposure, and the supplied Agent-Native guide treats context as scarce reasoning workspace. A model is therefore selected only when it governs a material decision.
