#!/usr/bin/env bash
set -euo pipefail
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
export PYTHONDONTWRITEBYTECODE=1
python3 scripts/static_verify.py
python3 scripts/verify_prompt_profiles.py
python3 scripts/prompt_quality_eval_test.py
python3 scripts/verify_stage_program.py
python3 scripts/verify_live_stage_receipts.py
python3 scripts/provider_smoke.py
python3 - <<'PY'
from pathlib import Path
for path in sorted(Path('scripts').glob('*.py')):
    compile(path.read_text(encoding='utf-8'), str(path), 'exec')
print('PASS Python syntax')
PY
for script in scripts/*.sh; do bash -n "$script"; done
printf '%s\n' 'PASS shell syntax'
if command -v node >/dev/null 2>&1; then
  node --check ui/app.js
  node --test scripts/ui_profile_test.cjs
  printf '%s\n' 'PASS JavaScript syntax'
else
  echo "SKIP_ENV JavaScript syntax: missing node" >&2
fi
printf '%s\n' 'PASS portable verification'
