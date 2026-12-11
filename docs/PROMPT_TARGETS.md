# Prompt Targets — v7 clean-break contract

## Public type contract

Exactly three consumer prompt types exist:

| `target.type` | Fixed model | Profile | Strategy |
|---|---|---|---|
| `frontier` | `gpt-6-astra` | `frontier-20260905.1` | `frontier_autonomy` |
| `default` | `gpt-5.6-sol` | `default-20260905.1` | `lean_outcome` |
| `previous` | `gpt-4.1` | `previous-20260905.1` | `explicit_workflow` |

`default` is the default. Type is the stable target identity; a second model selector would create two authorities for the same state and is therefore removed.

Valid input:

```json
{"target":{"type":"default"},"case":"auto"}
```

Invalid input examples:

```json
{"target":{"type":"astra"},"case":"auto"}
{"target":{"type":"previous","model":"gpt-4.1"},"case":"debugging"}
{"target":{"type":"future"},"case":"auto"}
```

Unknown properties, target types and cases fail closed. There are no legacy aliases.

## Cases

The same canonical contract can be rendered through 17 case-specific strategies:

`repository_analysis`, `repository_comparison`, `research`, `product_definition`, `architecture`, `planning`, `implementation`, `debugging`, `refactoring`, `review`, `verification`, `ui_design`, `release`, `operations`, `retirement`, `structured_output`, `agent_development`.

`auto` deterministically resolves from the validated contract classification. A case hint cannot override task, scope, authority, constraints, acceptance criteria or evidence rules.

## State and authority

```text
PromptOptions(target.type, case)
  → strict decode
  → resolve case
  → select exactly one checked-in recipe
  → pure render(canonical contract, recipe)
  → RenderingMetadata
```

Target selection has no side effect. It does **not**:

- select the LLM used to draft the canonical contract,
- grant tools or filesystem/network access,
- widen permission,
- enable subagents or programmatic tool calling,
- publish or execute anything.

Those are separate environment/provider authorities.

## Rendering metadata

Every new rendered result records the actual resolved consumer identity:

```json
{
  "target": {"type": "frontier"},
  "model": "gpt-6-astra",
  "resolvedCase": "implementation",
  "profileId": "frontier-20260905.1",
  "strategy": "frontier_autonomy",
  "researchedAsOf": "2026-09-05",
  "sourceIds": ["OA-ASTRA-GUIDE"],
  "qualification": "NOT_LIVE_EVALUATED"
}
```

Saved legacy records without rendering metadata remain explicitly unknown; UI selection does not relabel them.

## CLI

```bash
prompt-contract compile examples/queue-repair.json --type default --case debugging
prompt-contract compile examples/queue-repair.json --type frontier --case research
prompt-contract compile examples/queue-repair.json --type previous --case debugging --json
prompt-contract ask "Compare two repositories" --type frontier --case repository_comparison
prompt-contract stage build "Fix queue recovery" --type default --case debugging
```

`--model` is rejected.

## Machine contracts

- `schemas/prompt-options.schema.json`
- `schemas/rendering.schema.json`
- copies embedded in provider/simple/compilation/library schemas
- `src/prompt_profile.rs` is the runtime owner of type → model/strategy mapping
