# Vergerail (vendored)

Vergerail `0.3.0` is the pinned, type-safe Rust bridge used by the `prompt-contract-vergerail` adapter to run OpenAI Codex app-server as an owned local child process.

This vendored copy retains only the library, protocol provenance, pinned runtime identity, tests, and security documentation needed by promptContract. It is not a generic provider registry, HTTP SDK, daemon, or promptContract domain layer.

Supported runtime contract:

- Codex app-server `0.147.0`
- Apple silicon macOS (`aarch64-apple-darwin`)
- Rust `1.97.1`
- dedicated managed `CODEX_HOME`

The default home policy accepts only an empty or already marked dedicated
home. A consumer that owns a canonical application home may explicitly enable
one stricter bootstrap state: a single current-user-owned, mode `0600`,
non-linked `auth.json`. Vergerail preserves that file without reading or
copying it and rejects every other unmarked non-empty state.

The promptContract adapter uses a read-only, text-only session, denies approval requests, audits live events and the durable completed turn, and rejects any observed command or file change.

Upstream license: Apache-2.0. See `LICENSE`, `NOTICE`, and `SECURITY.md`.
