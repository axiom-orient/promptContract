#!/usr/bin/env bash
set -euo pipefail
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
export PYTHONDONTWRITEBYTECODE=1

scripts/verify-static.sh

missing=()
for command in cargo rustc rustfmt; do
  command -v "$command" >/dev/null 2>&1 || missing+=("$command")
done
if ((${#missing[@]})); then
  echo "SKIP_ENV Rust verification: missing ${missing[*]}" >&2
  exit 77
fi
if ! cargo clippy --version >/dev/null 2>&1; then
  echo "SKIP_ENV Rust verification: missing cargo-clippy" >&2
  exit 77
fi

TARGET=$(mktemp -d "${TMPDIR:-/tmp}/prompt-contract-target.XXXXXX")
live_output=""
cleanup() {
  rm -rf "$TARGET"
  [[ -z "$live_output" ]] || rm -f "$live_output"
}
trap cleanup EXIT
export CARGO_TARGET_DIR="$TARGET"

cargo fmt --all -- --check
cargo fmt --manifest-path vendor/vergerail/Cargo.toml --all -- --check
cargo test --locked --all-targets
cargo test --locked --doc
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked --bins
cargo test --manifest-path vendor/vergerail/Cargo.toml --locked --all-targets
cargo clippy --manifest-path vendor/vergerail/Cargo.toml --locked --all-targets -- -D warnings

BIN="$CARGO_TARGET_DIR/release/prompt-contract"
python3 scripts/verify_prompt_profiles.py --binary "$BIN"
python3 scripts/prompt_quality_eval.py --deterministic "$BIN"
"$BIN" experiment compare examples/quality/prompt-experiment.json >/dev/null
"$BIN" experiment fragments examples/quality/prompt-fragments.json >/dev/null
"$BIN" experiment propose examples/quality/prompt-fragments.json >/dev/null
python3 scripts/verify_stage_program.py
python3 scripts/cli_smoke.py "$BIN"
python3 scripts/mcp_smoke.py "$BIN"
python3 scripts/ui_smoke.py "$BIN"

browser_python=${PROMPT_CONTRACT_PLAYWRIGHT_PYTHON:-python3}
set +e
if [[ "$browser_python" == */* && ! -x "$browser_python" ]]; then
  echo "SKIP_ENV browser verification: Python executable not found: $browser_python" >&2
  browser_status=77
elif [[ "$browser_python" != */* ]] && ! command -v "$browser_python" >/dev/null 2>&1; then
  echo "SKIP_ENV browser verification: Python executable not found: $browser_python" >&2
  browser_status=77
else
  "$browser_python" scripts/ui_browser_smoke.py "$BIN"
  browser_status=$?
fi
set -e
if [[ $browser_status -eq 77 ]]; then
  echo "SKIP_ENV browser verification: install Python Playwright, set PROMPT_CONTRACT_PLAYWRIGHT_PYTHON, or set PROMPT_CONTRACT_CHROMIUM" >&2
elif [[ $browser_status -ne 0 ]]; then
  exit "$browser_status"
fi

if [[ ${PROMPT_CONTRACT_LIVE_PROVIDER_VERIFY:-0} == 1 ]]; then
  live_output=$(mktemp "${TMPDIR:-/tmp}/prompt-contract-live-provider.XXXXXX.json")
  LIVE_PROVIDER="$CARGO_TARGET_DIR/release/prompt-contract-vergerail"
  (
    unset PROMPT_CONTRACT_MODEL
    "$BIN" draft examples/repository-analysis-request.json \
      --provider "$LIVE_PROVIDER"
  ) >"$live_output"
  python3 scripts/prompt_quality_eval.py "$live_output"
else
  echo "NOT_RUN_EXTERNAL live Vergerail/Codex provider: set PROMPT_CONTRACT_LIVE_PROVIDER_VERIFY=1 with provider credentials and runtime" >&2
fi

echo "PASS full available verification"
