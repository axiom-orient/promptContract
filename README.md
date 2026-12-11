# promptContract 0.1.0

`promptContract` turns a natural-language development request into one validated, model-neutral work contract, then deterministically renders that contract for exactly one of three consumer targets.

| Type | Fixed consumer model | Strategy |
|---|---|---|
| `frontier` | `gpt-6-astra` | autonomous outcome completion with calibrated clarification, delegation and verification |
| `default` | `gpt-5.6-sol` | lean outcome-first instructions with compact authority and evidence boundaries |
| `previous` | `gpt-4.1` | explicit persistent, tool-grounded observable workflow |

`default` is the default type. There is no model selector and no compatibility alias. The target only controls deterministic prompt rendering; it never changes the contract-generation provider, tool availability, or action authority.

## Product boundary

```text
Natural-language request
  → validated ProviderRequest
  → ContractProvider effect
  → Question | ContractCandidate | ProviderFailure
  → canonical contract validation / authority-fit transition
  → deterministic target renderer
  → prompt + RenderingMetadata
```

A complete canonical contract skips the provider effect and goes directly through validation and deterministic rendering. Domain validation and rendering do not perform I/O. Provider execution, filesystem persistence, HTTP, MCP transport, and browser interaction stay at adapter/effect boundaries.

The contract is the authority-neutral semantic source of truth. Target recipes never grant permissions. Mental models contribute only a decision lens and an explicit governed decision; they are not authority and are not dumped into every prompt.

See [architecture](docs/ARCHITECTURE.md), [target contract](docs/PROMPT_TARGETS.md), [mental models](docs/MENTAL_MODELS.md), [Agent-Native boundary](docs/AGENT_NATIVE_TOOL_DESIGN.md), and [implementation review](docs/REVIEW_20260905.md).

Choose the development work your evidence supports, from diagnosis and experiments through verification and operation. See [development work prompts](docs/PROMPT_PROGRAM.md) and the [research and evaluation](docs/PROMPT_PROGRAM_EVAL.md).

For agent development, select a work stage and the `agent_development` case. The prompt includes dated engineering references and a check against the target project's installed SDK. To include the SDK release advertised at generation time, use the local runner:

```bash
scripts/run-local.sh agent-stage design openai-python "Design a read-only document search agent with a verifiable source ID and an explicit stop condition."
```

The Rust CLI implements `agent-stage`. The SDK names select the public release source for the agent under development. The CLI submits the release version, URL and UTC access date to the stage provider. A failed lookup stops generation. The local runner builds and starts the Rust CLI. [Agent development sources](research/agent-development.md)

## Usage

### Easy natural-language ask

```bash
scripts/run-local.sh ask "Analyze this repository and fix the root cause" --type default --case auto
```

The runner prepares the configured provider boundary and compiles the resulting canonical contract.

```bash
# Build locally with the pinned Rust 1.99.1 toolchain (package MSRV: 1.97.1).
cargo build --release --locked --bins

# Default: GPT-5.6 Sol
scripts/run-local.sh compile examples/queue-repair.json --type default --case debugging

# Frontier: GPT-6 Astra
scripts/run-local.sh compile examples/queue-repair.json --type frontier --case repository_analysis

# Previous: GPT-4.1
scripts/run-local.sh compile examples/queue-repair.json --type previous --case debugging --json

# Enumerate the only supported target types and cases.
scripts/run-local.sh profiles
```

`--model` is intentionally unsupported. Unknown type/case values fail closed.

## Provider boundary

The bundled provider adapter remains independent from the consumer target. It generates or revises the canonical contract; rendering is local and deterministic. The default configured generator model remains a provider concern and does not imply the target model.

```text
PROMPT_CONTRACT_PROVIDER=/path/to/provider scripts/run-local.sh ask "..."
```

There is no silent provider fallback. Provider/runtime/authentication failures remain explicit.

## Agent-Native contract

The project applies the supplied 2026.09 Agent-Native design as a scoped mental model rather than global prompt boilerplate:

```text
Discover → Inspect → bounded Transition → external Authority
         → Evidence → independent Verify → Recover
```

This keeps semantic state, stable identity, effects, evidence and recovery explicit where the task actually involves agent/tool interfaces while preserving prompt context for the user task.

## Consumer model research — checked 2026-09-05

- [Frontier / GPT-6 Astra](docs/RESEARCH_FRONTIER_20260905.md)
- [Default / GPT-5.6 Sol](docs/RESEARCH_DEFAULT_20260905.md)
- [Previous / GPT-4.1](docs/RESEARCH_PREVIOUS_20260905.md)
- machine-readable provenance: `research/*.sources.json`

OpenAI's official release note dates GPT-6 Astra to **2026-09-03**. The project records **2026-09-05** as the research/access date, not the first release date.

## Verification

Portable verification, which does not require Rust, is:

```bash
scripts/verify-static.sh
```

Full verification additionally requires the pinned Rust toolchain and includes format, tests, clippy, release build and binary-level CLI/MCP/UI checks:

```bash
scripts/verify.sh
```

No skipped check counts as success. See [verification contract](docs/VERIFICATION.md).

## Packaging

```bash
python3 scripts/package.py --sync-root-metadata
```

The default output is `dist/promptContract-0.1.0.zip`. The packager creates a safe allowlisted archive, re-extracts it, re-runs portable verification, compares path/content SHA-256/mode, and synchronizes root manifest/checksum metadata.

## License

MIT. See `LICENSE` and `NOTICE.md`.
