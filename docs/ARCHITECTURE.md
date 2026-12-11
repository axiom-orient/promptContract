# Architecture

## Product identity

`promptContract` is a provider-backed **semantic work-contract compiler plus deterministic target renderer**. It does not execute the generated work and does not turn a model profile into authority.

## Authoritative owners

| State | Owner | Non-owner |
|---|---|---|
| canonical work contract | contract decoder/validator in `src/contract*` | UI, target recipe, provider adapter |
| consumer target mapping | `src/prompt_profile.rs` | CLI/UI/MCP adapters |
| target recipe content | `prompts/frontier.json`, `prompts/default.json`, `prompts/previous.json` | provider |
| provider execution | `ContractProvider` port + command adapter | renderer |
| permission preference | request/settings boundary | target recipe |
| development work catalog and evidence transitions | `prompts/stage-program.json` and `src/stage_program.rs` | UI, provider |
| persisted prompt records | `src/library.rs` | browser DOM |
| browser interaction state | `ui/app.js` | server/domain core |

There is no second target-model selector. `target.type` resolves exactly one model.

## Actual call paths

### Natural language

```text
Input: ask/stage/UI/MCP request
  ↓ strict request decode
State transition: ProviderRequest + permission + PromptOptions
  ↓
Effect: ContractProvider::draft
  ↓ ResultEvent
Question
  └→ explicit question result
ProviderFailure
  └→ typed failure; no fallback
ContractCandidate
  ↓
State transition: canonical decode → invariants → provider-fit/authority validation
  ↓
Pure computation: resolve case → target recipe → render
  ↓
Output: prompt + canonical contract + provider metadata + RenderingMetadata
```

### Existing contract

```text
Input: contract + PromptOptions
  ↓ strict decode
State transition: canonical validation
  ↓
Pure computation: resolve case → target recipe → render
  ↓
Output: prompt + diagnostics + RenderingMetadata
```

No provider/model call occurs during re-render.

## Target boundary

```text
PromptTarget::Frontier → gpt-6-astra → prompts/frontier.json
PromptTarget::Default  → gpt-5.6-sol  → prompts/default.json
PromptTarget::Previous → gpt-4.1      → prompts/previous.json
```

Common renderer owns contract semantics: goal, classification/context, authority, scope, constraints, selected mental-model decisions, recovery, acceptance and evidence. A target renderer contributes only model/case strategy. This prevents model research from mutating the canonical contract.

## Effects

I/O is outside pure contract rendering:

- provider process invocation,
- HTTP/MCP transport,
- prompt library filesystem writes,
- browser clipboard/download/open,
- time/process signals.

Provider success/failure returns through an explicit result contract. UI rerender failure preserves the previous prompt/provenance rather than relabeling or destroying it.

## Concurrency and stale results

The browser uses monotonically increasing request sequence identities for stage/library async reads; late results do not replace a newer selection. Provider process lifecycle has a bounded timeout/process-group boundary in its adapter. No actor/lock/channel is added to pure rendering because there is no shared mutable domain state there.

## Mental models

`src/mental_models.rs` is the authoritative registry. Contracts can select a bounded set of known IDs with both `lens` and `decision`; schema mirrors the registry and runtime validation fails closed on unknown/duplicate/excess selections. The new `agent-native-contract` model applies the supplied 2026.09 guide only when relevant.

## Adapters

CLI, MCP, HTTP UI and library are adapters around the same contract/render functions. Transport names are not domain entities. Target logic must not be reimplemented in adapters.
