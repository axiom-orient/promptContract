#!/usr/bin/env python3
"""Mirror validator for PR 4 neutral target.

Usage:
    python3 validate-neutral.py examples/neutral-target.json

Exit 0 on PASS, 1 on NEEDS_FIX. Mirrors src/neutral.rs:
- target must be frontier/default/previous/neutral
- neutral render must not contain a model name (gpt-, Claude,
  Gemini, Llama, case-insensitive)
"""
import json
import sys
from pathlib import Path

TARGETS = {"frontier", "default", "previous", "neutral"}
MODEL_NAMES = ("gpt-", "gpt ", "claude", "gemini", "llama")


def main():
    if len(sys.argv) != 2:
        print("Usage: python3 validate-neutral.py <neutral-target.json>")
        return 1
    doc = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    findings = []
    target = doc.get("target")
    if target not in TARGETS:
        findings.append("target must be frontier/default/previous/neutral")
    prompt = doc.get("canonical_prompt") or ""
    if not prompt.strip():
        findings.append("canonical_prompt must not be empty")
    if target == "neutral":
        lower = prompt.lower()
        if any(name in lower for name in MODEL_NAMES):
            findings.append("neutral render must not contain a model name")
    if findings:
        print("verdict: NEEDS_FIX")
        for finding in findings:
            print(f"- {finding}")
        return 1
    print("verdict: PASS")
    print(f"target: {target}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
