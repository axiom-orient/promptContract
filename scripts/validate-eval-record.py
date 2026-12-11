#!/usr/bin/env python3
"""Mirror validator for PR 5 eval record + MCP pin.

Usage:
    python3 validate-eval-record.py examples/eval-record.json

Exit 0 on PASS, 1 on NEEDS_FIX. Mirrors src/eval_record.rs:
- prompt_sha256 must be 64 lowercase hex characters
- mcp_protocol_version must be 2026-07-28
- evaluation_level defaults to not_live_evaluated
- no unknown fields
"""
import json
import re
import sys
from pathlib import Path

ALLOWED = {
    "prompt_sha256",
    "mcp_protocol_version",
    "evaluation_level",
    "evaluation_date",
    "n_runs",
}
LEVELS = {"not_live_evaluated", "synthetic", "live"}


def main():
    if len(sys.argv) != 2:
        print("Usage: python3 validate-eval-record.py <eval-record.json>")
        return 1
    record = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    findings = []
    unknown = set(record) - ALLOWED
    if unknown:
        findings.append(f"unknown fields: {sorted(unknown)}")
    if not re.fullmatch(r"[0-9a-f]{64}", record.get("prompt_sha256") or ""):
        findings.append("prompt_sha256 must be 64 lowercase hex characters")
    if record.get("mcp_protocol_version") != "2026-07-28":
        findings.append("mcp_protocol_version must be 2026-07-28")
    level = record.get("evaluation_level", "not_live_evaluated")
    if level not in LEVELS:
        findings.append("evaluation_level must be not_live_evaluated/synthetic/live")
    if findings:
        print("verdict: NEEDS_FIX")
        for finding in findings:
            print(f"- {finding}")
        return 1
    print("verdict: PASS")
    print(f"evaluation_level: {level}")
    print("mcp_protocol_version: 2026-07-28")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
