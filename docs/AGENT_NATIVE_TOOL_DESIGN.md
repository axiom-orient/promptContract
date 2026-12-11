# Agent-Native Contract Boundary

This project-local document is the implementation projection of the user-supplied **Agent-Native Tool Design — Core Laws & Design Guide — 2026.09**. It is intentionally narrower than the source: only concepts that affect promptContract's own domain boundary are copied into the product contract.

## Identity

An agent-facing interface should expose semantic state and independently meaningful transitions rather than a digital imitation of a human UI or a raw endpoint dump.

The six required meanings are:

```text
Discovery    — what capability exists?
Observation  — what is true now?
Transition   — what bounded change is requested?
Authority    — what is permitted externally?
Evidence     — what actually happened?
Recovery     — what follows failure/uncertainty?
```

## Projection into promptContract

| Surface | Owner here |
|---|---|
| Discovery | `/api/profiles`, `profiles`, mental-model catalog, MCP tool/list contracts |
| Observation | canonical work contract + explicit rendering/provider metadata |
| Transition | strict decode/validation plus deterministic render; provider draft is a separate effect |
| Authority | `PermissionPreference` + provider/executor boundary; target profiles never grant authority |
| Evidence | diagnostics, provider metadata, rendering provenance, verification requirements |
| Recovery | actionable provider errors, preserved prior UI result on rerender failure, no silent fallback |

The natural-language prompt is presentation. Structured contracts and metadata define machine state.

## Mental model

Registry id: `agent-native-contract`

Use it only when agent/tool/MCP/execution-interface design materially affects the requested decision. The rendered prompt carries the selected **lens** and **decision**, not this entire document. This avoids schema/context dumps while preserving the relevant design constraint.

Canonical lens:

> What state matters, what bounded transition changes it, what authority permits that change, what evidence proves the outcome, and how can the caller recover?

## Design tests

For agent-facing work, ask only the applicable questions:

- Is the semantic domain exposed instead of UI gestures/backend endpoint shape?
- Can a target be addressed by stable identity and current revision?
- Is a mutation's effect/precondition/authority explicit before execution?
- Does the result contain evidence rather than only `success=true`?
- Can success be verified independently?
- Can ambiguous post-effect failure be recovered via identity/status/receipt?
- Is long-running work addressable as lifecycle state rather than a hanging call?
- Is only relevant state/schema loaded into model context?

## External corroboration checked 2026-09-05

The supplied guide's MCP statements were checked against the current MCP sources: protocol revision `2026-07-28` removes protocol sessions/initialization and uses explicit per-request state/capability metadata; the Aug 22 roadmap identifies progressive capability discovery and a single clearer result contract as active priorities. These corroborate the local mental model but do not alter promptContract's transport contract by themselves.
