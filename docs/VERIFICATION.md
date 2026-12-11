> The current source revision is `prompt-contract-0.1.0-20261211.1`.
> [REVIEW_20260905.md](REVIEW_20260905.md) records the September 5 review.
> Provider run receipts qualify the revision they tested.

# Verification

## Status vocabulary

- `PASS`: command executed and passed
- `FAIL`: command executed and failed
- `NOT_RUN_TOOLCHAIN`: required compiler/tool is absent
- `NOT_RUN_EXTERNAL`: provider account/runtime/model is not exercised
- `STATICALLY_REVIEWED`: code/contract inspected without executing that runtime

## Portable gate

```bash
./scripts/verify-static.sh
```

It verifies:

- package identity and revision
- contract/provider/draft/outcome schemas and fixtures
- one provider port and one command adapter
- Vergerail vendor identity and product-only vendor inventory
- no provider registry or browser heuristic compiler
- provider question → contract, explicit failure, and invalid-request fixture paths
- UI asset and state-recovery contract
- repo-owned work catalog, conditional paths, authority requirements, and registered Mental Model IDs
- integrity of the August 2026 receipts from the original program
- source hygiene and Rust lexical delimiters
- fail-closed delivery manifest, content hashes, and executable modes
- Python, shell, and JavaScript syntax where available

The fixture provider is a transport test double. It does not claim model quality or external provider success.
The stage program verifier is `python3 scripts/verify_stage_program.py`; it has
no dependency on external prompt directories. Rust tests also check the actual serialized context limit.

## Complete Rust gate

```bash
./scripts/verify.sh
```

Order:

1. portable gate
2. `cargo fmt --check`
3. root tests and documentation tests
4. root Clippy with warnings denied
5. release build
6. vendored Vergerail format/tests/Clippy
7. CLI smoke
8. MCP smoke
9. loopback HTTP smoke
10. browser smoke when Python Playwright is configured; an installed Chrome/Edge can be used instead of bundled Chromium
11. repo-owned stage-program verification
12. deterministic repository-completion/implementation/review prompt quality cases
13. optional live provider run

The script exits 77 after portable verification when Rust tools are unavailable. This is not success or failure of Rust code.

## Live provider gate

```bash
PROMPT_CONTRACT_LIVE_PROVIDER_VERIFY=1 \
PROMPT_CONTRACT_CODEX_HOME="$HOME/.local/share/prompt-contract/codex-home" \
./scripts/verify.sh
```

Required evidence:

- authenticated account
- freshly built `prompt-contract-vergerail` selected explicitly
- exact `vergerail-codex-app-server` identity, catalog-visible
  default `gpt-5.6-luna` request, and token usage
- compiled `promptContract` repository-analysis result
- analysis, improvement, and review stages preserved
- CLI, MCP, UI, and the exact `cargo build --release --locked` and
  `cargo test --locked` commands preserved in `verification`
- user-mentioned provider failure, timeout, restart, and recovery behavior
  preserved in `failure_scenarios`
- one or two decision-relevant Mental Models with internal questions and
  imperative governed decisions; only the decisions render
- requirements checked in their contract fields instead of one global token scan
- unrelated queue fixture content absent
- no command/file-change/effect evidence
- clean shutdown

`scripts/prompt_quality_eval.py` enforces this bounded rubric. Its
`--deterministic` mode uses transport-free representative contracts; its
authenticated mode accepts one optional draft-response JSON path or stdin and
requires authenticated provider metadata and usage. A clarification
question, fixture response, generic title, or unrelated queue prompt
fails the live gate.

The current app-server turn result does not expose authoritative backend model
routing. The gate proves the requested catalog model, not the actual served
backend model; that distinction remains explicit.

A fixture run must never be reported as this gate. The provider metadata proves
the requested model and observed usage, not authoritative backend routing; the
actual served model remains `[UNVERIFIED]`.

### Browser gate

Bundled Chromium is optional. The browser smoke accepts an explicit Python environment and automatically uses installed Google Chrome on macOS when available:

```bash
PROMPT_CONTRACT_PLAYWRIGHT_PYTHON=/path/to/venv/bin/python \
./scripts/verify.sh
```

Set `PROMPT_CONTRACT_CHROMIUM` only when a specific browser executable should be selected.

Historical Chrome measurements used the retired five-section renderer and are
not current acceptance evidence. Current UI acceptance requires the same
Goal/Context/Guidance/Done shape and semantic quality rules as CLI and
MCP. Deterministic `ui_browser_smoke.py` remains the download-proof gate.

A live UI run is current evidence only when its record names the repository
revision, requested provider model, observed provider metadata, exercised UI
actions, output hashes, and bounded process teardown. Measurements from an
earlier run are historical and must not be carried forward as current
acceptance evidence.

## Feature matrix

| Requirement | Implementation | Verification |
|---|---|---|
| Easy natural-language entry | `ask`, `scripts/run-local.sh ask`, MCP `{"request":"..."}` | CLI/MCP smoke, focused constructor tests |
| Replace provider without changing core | `ContractProvider` + command protocol | unit/static checks, CLI/MCP/UI fixture smoke |
| No silent fallback | `CommandProvider` exit/envelope matching | provider failure probes |
| Provider output is not authoritative | `draft()` calls canonical compiler; stage context is advisory | invalid-contract and stage-fit tests |
| Provider cannot raise authority | common request/contract authority fit guard; external effects require structured permission | malicious provider, prose-approval rejection, and auto read-only tests |
| Stage meaning is structural | exact canonical requirement and 1–2 Mental Models; read-only verify and approved release | Rust stage validation, CLI dispatch and HTTP approval tests |
| Easy conversation UX | `/api/draft`, bounded in-memory state, prompt search and session history | HTTP/browser smoke |
| Ask only material question | provider result contract | fixture question and protocol validation |
| Preserve deterministic direct compilation | `compile`/`validate` | CLI/core tests |
| Isolate external effects | Vergerail read-only/text-only audit | adapter tests and optional live gate |
| Bounded resources | protocol/body/stream/time limits | boundary tests and static checks |
| Failure recovery | process kill/wait/join; UI turn rollback | provider/UI smoke |
| First-use live flow | adapter `--login`; `run-local.sh login/ui` | adapter tests; live gate |
| Prompt semantic quality | representative repository request + strict evaluator | optional authenticated live gate |
| Deterministic delivery | `scripts/package.py` | double-build hash, CRC, manifest, clean extraction |

## Adversarial cases

Maintained tests cover:

- malformed or oversized request
- non-alternating conversation
- wrong request ID/version/operation
- question with too many suggestions
- contract rejected by canonical core
- provider nonzero/success mismatch
- explicit provider error
- timeout/resource boundary
- timeout cleanup of a descendant in its own process group
- HTTP content type/body size
- UI provider failure and retryable input restoration
- MCP initialize/initialized ordering, reserved metadata, ping liveness, version
  negotiation, overload bounds, and unknown tool
- provider authority escalation, negated approval, and explicit auto read-only intent
- altered stage context, missing or negated requirements, missing Mental Models, and release without structured scope approval

## Packaging gate

```bash
python3 scripts/package.py --sync-root-metadata
```

The package script names the default ZIP from the Cargo package version. It builds the archive twice and requires identical SHA-256. It validates CRC, duplicate and unsafe paths, inventory, file size, SHA-256, executable modes, `SHA256SUMS.txt`, and portable verification from a clean extraction.
`--sync-root-metadata` also updates the root delivery inventory after a source
change; omit it when only rebuilding the archive from an already synchronized
tree.

## Cleanup and local-only policy

```bash
scripts/clean.sh --dry-run
scripts/clean.sh
```

The clean command owns only reproducible Cargo output, repository-local Python
caches, platform debris, and optional package output. It keeps `dist/` unless
`--all-generated` is explicit. Source inputs and delivery manifests are never
classified as disposable. Source hygiene ignores VCS internals and generated
output, but fails on debris inside maintained source paths. GitHub Actions,
CI/CD, and release automation are out of scope; no `.github/workflows` surface
is maintained.
