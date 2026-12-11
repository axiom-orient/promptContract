#!/usr/bin/env bash
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

if [[ -n ${PROMPT_CONTRACT_BUILD_DIR:-} ]]; then
  export CARGO_TARGET_DIR=$PROMPT_CONTRACT_BUILD_DIR
elif [[ -n ${XDG_CACHE_HOME:-} ]]; then
  export CARGO_TARGET_DIR="$XDG_CACHE_HOME/prompt-contract/target"
elif [[ -n ${HOME:-} ]]; then
  export CARGO_TARGET_DIR="$HOME/.cache/prompt-contract/target"
else
  echo "HOME, XDG_CACHE_HOME, or PROMPT_CONTRACT_BUILD_DIR must be set" >&2
  exit 64
fi

BIN="$CARGO_TARGET_DIR/release/prompt-contract"
PROVIDER_BIN="$CARGO_TARGET_DIR/release/prompt-contract-vergerail"
SUPERVISOR_BIN="$CARGO_TARGET_DIR/release/prompt-contract-provider-session"

usage() {
  cat <<'USAGE'
Usage:
  scripts/run-local.sh build
  scripts/run-local.sh login
  scripts/run-local.sh ask [TEXT...] [--json]
  scripts/run-local.sh profiles
  scripts/run-local.sh stages [--json]
  scripts/run-local.sh stage <ID> [TEXT...] [--json]
  scripts/run-local.sh agent-stage <ID> <openai-python|openai-js> "TASK" [--json]
  scripts/run-local.sh mcp
  scripts/run-local.sh ui [--bind HOST:PORT] [--no-open]
  scripts/run-local.sh compile [CONTRACT.json|-] [--json]
  scripts/run-local.sh validate [CONTRACT.json|-] [--json]
  scripts/run-local.sh experiment <compare|fragments|propose> [INPUT.json|-]

ask, stage and compile also accept --type frontier|default|previous and
--case CASE. These select the output consumer, not the generator model.

login, ask, stage, mcp, and ui use one persistent Vergerail-managed OAuth home
and the real provider. PROMPT_CONTRACT_CODEX_HOME may override it. Transport
fixtures are internal verification inputs and are not exposed as local-run
commands.
USAGE
}

build() {
  cargo build --release --locked --bins
}

require_binary() {
  if [[ ! -x "$BIN" || ! -x "$PROVIDER_BIN" || ! -x "$SUPERVISOR_BIN" \
    || "$ROOT/Cargo.toml" -nt "$BIN" || "$ROOT/Cargo.lock" -nt "$BIN" \
    || "$ROOT/REVISION" -nt "$BIN" \
    || -n $(find "$ROOT/src" "$ROOT/schemas" "$ROOT/examples" "$ROOT/prompts" \
      "$ROOT/ui" "$ROOT/scripts" "$ROOT/research" "$ROOT/vendor/vergerail" -type f -newer "$BIN" \
      -print -quit) ]]; then
    build
  fi
}

configure_live_provider() {
  export PROMPT_CONTRACT_PROVIDER_WORKSPACE=${PROMPT_CONTRACT_PROVIDER_WORKSPACE:-$ROOT}
  export PROMPT_CONTRACT_RUNTIME_DOWNLOAD=${PROMPT_CONTRACT_RUNTIME_DOWNLOAD:-if-missing}
}

command=${1:-help}
if [[ $# -gt 0 ]]; then
  shift
fi

case "$command" in
  build)
    [[ $# -eq 0 ]] || { echo "build does not accept arguments" >&2; exit 64; }
    build
    ;;
  login)
    [[ $# -eq 0 ]] || { echo "login does not accept arguments" >&2; exit 64; }
    require_binary
    configure_live_provider
    exec "$PROVIDER_BIN" --login
    ;;
  ask)
    require_binary
    configure_live_provider
    exec "$BIN" ask --provider "$PROVIDER_BIN" "$@"
    ;;
  stages)
    require_binary
    exec "$BIN" stages "$@"
    ;;
  stage|agent-stage)
    require_binary
    configure_live_provider
    exec "$BIN" "$command" "$@" --provider "$PROVIDER_BIN"
    ;;
  mcp)
    [[ $# -eq 0 ]] || { echo "mcp does not accept arguments" >&2; exit 64; }
    require_binary
    configure_live_provider
    exec "$BIN" mcp --provider "$PROVIDER_BIN"
    ;;
  ui)
    require_binary
    configure_live_provider
    exec "$BIN" ui --provider "$PROVIDER_BIN" "$@"
    ;;
  compile|validate|profiles)
    require_binary
    exec "$BIN" "$command" "$@"
    ;;
  experiment)
    require_binary
    exec "$BIN" experiment "$@"
    ;;
  help|-h|--help)
    usage
    ;;
  *)
    echo "unknown local-run command: $command" >&2
    usage >&2
    exit 64
    ;;
esac
