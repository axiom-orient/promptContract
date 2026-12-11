# Provider Boundary

## Why one port exists

Natural-language interpretation changes by provider. Contract validation and rendering do not. The project therefore defines exactly one application port:

```rust
trait ContractProvider {
    fn generate(&self, request: &ProviderRequest) -> Result<ProviderEnvelope, ProviderClientError>;
}
```

The product adapter is `CommandProvider`. Any replacement provider implements the process protocol; it does not require a new Rust domain module.

## Selection

Provider resolution order:

1. `--provider PATH`
2. `PROMPT_CONTRACT_PROVIDER`
3. sibling `prompt-contract-vergerail`

A single-component executable name may be resolved by the operating system. A path with directory components is checked as an existing regular file before use.

The easy CLI `ask` path and MCP `{"request":"..."}` shape are translated
into the same validated one-message `ProviderRequest`: workspace `.`,
permission `auto`, mental models `auto`, and response language inferred from
Hangul (Korean) or defaulted to English. Simple input is limited to 2,048
Unicode characters and 8,192 UTF-8 bytes. Use full `ProviderRequest` JSON for
explicit multi-turn conversations and settings.

Explicit settings are hard limits on provider-generated contracts:
`permission=read_only` requires read-only authority,
`permission=local_write` permits at most local-write authority, and
`permission=external_side_effect` requires that exact authority plus an approval
gate. `permission=auto` never authorizes external or destructive effects from
natural-language phrases; use the structured setting or CLI flag. In addition,
`mentalModels=off` requires an empty selection. `auto` remains conservative;
it permits at most local writes unless the prose explicitly requires read-only.

From a source checkout, agents should launch the authenticated MCP server with
`scripts/run-local.sh mcp`. The wrapper pins the sibling Vergerail provider;
direct `prompt-contract mcp` remains available for explicitly configured
advanced environments.

## Generator versus prompt consumer

`PROMPT_CONTRACT_MODEL` selects the authenticated **contract generator** and defaults to `gpt-5.6-luna`. Use `settings.promptOptions` to select the final prompt's consumer strategy. Omitted options use `default` rendering and automatic case selection.

Schema version 1 now accepts the additive optional `settings.promptOptions` field. The bundled adapter understands it; an external adapter that strictly rejects unknown settings must adopt the updated request schema. A compiled DraftResponse includes required `rendering` provenance under the new response schema. See [typed outputs](PROMPT_TARGETS.md) for the exact supported models and intentional 7.0 changes.

## Command protocol

Input:

- one UTF-8 JSON `ProviderRequest` on stdin
- maximum 128 KiB
- schema version 1
- operation `draft-development-contract`
- 1–24 alternating messages ending in a user message
- optional current contract and bounded settings

Output:

- one UTF-8 JSON `ProviderEnvelope` on stdout
- maximum 1 MiB
- bounded stderr of 64 KiB
- matching request ID and schema version
- provider attempt count from 1 through 3
- success envelope plus exit 0, or error envelope plus nonzero exit

Schemas:

- `schemas/provider-request.schema.json`
- `schemas/provider-envelope.schema.json`
- `schemas/draft-response.schema.json`

No log text may be written to stdout. Provider-specific diagnostics belong on stderr or inside the typed error body.

## Process semantics

The command adapter:

- uses no shell;
- serializes once;
- writes stdin while draining stdout/stderr concurrently;
- applies one deadline to process startup, pipe backpressure, and completion;
- permits the bundled adapter's documented 30-minute maximum turn plus one minute of command-boundary headroom;
- starts the adapter through a tiny `setsid` supervisor and terminates only PIDs
  that remain members of that owned session on timeout, pipe failure, or
  successful response completion;
- rejects oversized streams, invalid UTF-8/JSON, identity mismatch, and exit/envelope mismatch;
- never selects a second provider or a local heuristic after failure.

On macOS the host serializes subprocess creation because pipe creation and
close-on-exec setup may be separate operations. The MCP regression holds
providers open until each has received stdin EOF and checks every response
after releasing the workers. Model turns and pipe I/O run outside the launch
lock.

There is no automatic command retry. A caller may explicitly repeat a retryable failure with a new request ID.

## Vergerail adapter

`prompt-contract-vergerail` is the included provider executable. It uses vendored Vergerail `0.3.0` and a pinned Codex app-server runtime.

One active Vergerail client owns a dedicated OAuth home at a time. If another client holds it, the adapter returns `PROVIDER_BUSY` with `retryable=true`. Retry after the active generation or login exits.

The adapter resolves one canonical home automatically:

```text
$XDG_DATA_HOME/prompt-contract/codex-home
or $HOME/.local/share/prompt-contract/codex-home
```

An explicit override remains available:

```bash
PROMPT_CONTRACT_CODEX_HOME=/dedicated/authenticated/codex/home
```

Authenticate that home once with the included adapter:

```bash
prompt-contract-vergerail --login
```

For a source checkout, `scripts/run-local.sh login` resolves the dedicated home,
the pinned runtime, opens browser OAuth when needed, waits for completion, and
shuts the runtime down. If the canonical promptContract home initially contains
only a private current-user `auth.json`, Vergerail preserves it and establishes
the normal managed-home marker/config around it. It never reads or copies the
credential and still rejects the general Codex home or any other unmarked state.
An explicit home override remains strict unless it is exactly the resolved
canonical promptContract path.

Optional configuration:

| Variable | Default | Contract |
|---|---|---|
| `PROMPT_CONTRACT_MODEL` | `gpt-5.6-luna` | requested model, which must exist in the authenticated catalog |
| `PROMPT_CONTRACT_PROVIDER_WORKSPACE` | current directory | existing directory; read-only session root |
| `PROMPT_CONTRACT_CODEX_PACKAGE` | none | explicit pinned runtime package |
| `PROMPT_CONTRACT_RUNTIME_DOWNLOAD` | `never` | `never` or `if-missing` |
| `PROMPT_CONTRACT_TURN_TIMEOUT_MS` | `600000` | 5000–1800000 |

The adapter:

1. verifies runtime, account, and model availability;
2. starts one read-only, text-only persistent session;
3. sends the Mental Model catalog as developer context and constrains the final
   message with the pinned app-server's `turn/start.outputSchema`;
4. treats conversation and settings as untrusted user data;
5. consumes live events and denies every approval request;
6. audits the exact durable turn for command/file-change evidence;
7. locally validates a contract candidate;
8. allows up to two correction turns when a candidate is invalid, for three total attempts;
9. closes the session and app-server explicitly.

Initial generation targets the shortest prompt that preserves material semantics.
Repair instructions remove
cross-field repetition and routine steps the executing model can infer. They
must still keep every user-supplied executable command verbatim in
`verification`, explicit authority and approval boundaries, and applicable
failure, timeout, restart, and recovery behavior in `failure_scenarios`.

`--login` is the adapter's only command mode. Normal invocation remains the
unchanged stdin/stdout provider protocol.

Any command, command output, file change, approval request, unsupported warning, or unsupported durable item invalidates the provider result.

The model returns a single `result` containing the question or the contract.
The adapter derives its output shape from the canonical contract and provider
schemas. The Rust compiler and request-fit checks still enforce conditional
fields, authority, work-stage semantics, and governed Mental Model decisions.
The command provider envelope retains its existing wire format. [Structured model outputs](https://developers.openai.com/api/docs/guides/structured-outputs)

## Replacing Vergerail

A replacement provider needs only to:

- read and validate the request schema;
- return one question or one strict contract candidate;
- preserve request identity;
- obey stream and exit semantics;
- expose failures explicitly.

It must not bypass local compilation. Provider names, SDK types, authentication objects, or model-specific settings do not enter the contract domain.

## Security boundary

- The UI is loopback-only.
- Provider request data is untrusted.
- The included adapter has no execution or write authority.
- Credentials stay in one persistent Vergerail-managed OAuth home, not in request JSON. Vergerail can bootstrap that canonical home from one private `auth.json` without reading or copying it, and deliberately rejects the general Codex home because it must own its runtime configuration.
- External runtime download is off by default.
- Failure details are bounded.

## Research basis

- OpenAI Codex app-server: <https://developers.openai.com/codex/app-server/>
- Codex non-interactive and safe execution: <https://developers.openai.com/codex/non-interactive/>
- OpenAI GPT-5.6 prompting guidance: <https://developers.openai.com/api/docs/guides/latest-model>
- Hexagonal architecture origin: Alistair Cockburn, “Hexagonal Architecture”

These sources justify a stable boundary around provider I/O and explicit execution authority. They do not justify additional layers where no implementation variation exists.
