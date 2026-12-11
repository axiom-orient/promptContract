#!/usr/bin/env bash
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

usage() {
  cat <<'USAGE'
Usage: scripts/clean.sh [--dry-run] [--all-generated]

Default: remove Cargo build output and repository-local caches while keeping
the current package in dist/.

--dry-run        show the exact cleanup scope without changing files
--all-generated  also remove dist/ package output
USAGE
}

dry_run=0
all_generated=0
for argument in "$@"; do
  case "$argument" in
    --dry-run) dry_run=1 ;;
    --all-generated) all_generated=1 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown clean option: $argument" >&2; usage >&2; exit 64 ;;
  esac
done

size_bytes() {
  local path=$1
  if [[ -e "$path" || -L "$path" ]]; then
    du -sk "$path" | awk '{print $1 * 1024}'
  else
    printf '0\n'
  fi
}

cache_paths() {
  find "$ROOT" \
    -path "$ROOT/.git" -prune -o \
    \( -type d \( -name '__pycache__' -o -name '.pytest_cache' \) -o \
       -type f \( -name '*.pyc' -o -name '*.log' -o -name '.DS_Store' \) \) \
    -print
}

show_scope() {
  printf 'clean root: %s\n' "$ROOT"
  printf 'build output: target/ (%s bytes)\n' "$(size_bytes "$ROOT/target")"
  printf 'package output: dist/ (%s bytes)%s\n' "$(size_bytes "$ROOT/dist")" \
    "$([[ $all_generated -eq 1 ]] && printf ' [remove]' || printf ' [keep]')"
  printf 'local caches and platform debris:\n'
  cache_paths | sed "s#^$ROOT/##" | sort
}

show_scope
if [[ $dry_run -eq 1 ]]; then
  if command -v cargo >/dev/null 2>&1; then
    cargo clean --manifest-path "$ROOT/Cargo.toml" --target-dir "$ROOT/target" --dry-run
  else
    echo 'SKIP_ENV cargo clean preview: cargo not found' >&2
  fi
  exit 0
fi

before_target=$(size_bytes "$ROOT/target")
before_dist=$(size_bytes "$ROOT/dist")
before_cache=$(cache_paths | while IFS= read -r path; do size_bytes "$path"; done | awk '{total += $1} END {print total + 0}')

if command -v cargo >/dev/null 2>&1; then
  cargo clean --manifest-path "$ROOT/Cargo.toml" --target-dir "$ROOT/target"
elif [[ -e "$ROOT/target" ]]; then
  echo 'cargo is required to remove target/ safely; use --dry-run or install Rust' >&2
  exit 77
fi

while IFS= read -r path; do
  [[ -n "$path" ]] || continue
  if [[ -d "$path" && ! -L "$path" ]]; then
    rm -rf -- "$path"
  else
    rm -f -- "$path"
  fi
done < <(cache_paths | sort -r)

if [[ $all_generated -eq 1 && -e "$ROOT/dist" ]]; then
  rm -rf -- "$ROOT/dist"
fi

after_target=$(size_bytes "$ROOT/target")
after_dist=$(size_bytes "$ROOT/dist")
after_cache=$(cache_paths | while IFS= read -r path; do size_bytes "$path"; done | awk '{total += $1} END {print total + 0}')
printf 'removed target bytes: %s\n' "$((before_target - after_target))"
printf 'removed cache/debris bytes: %s\n' "$((before_cache - after_cache))"
printf 'removed dist bytes: %s\n' "$((before_dist - after_dist))"
printf 'PASS clean: target=%s dist=%s cache/debris=%s\n' \
  "$(size_bytes "$ROOT/target")" "$(size_bytes "$ROOT/dist")" "$(size_bytes "$ROOT/.DS_Store")"
