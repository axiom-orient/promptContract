#!/usr/bin/env python3
"""Mirror validator for PR 1 handoff notes, no cargo needed.

Usage:
    python3 validate-handoff.py examples/handoff-queue-repair.json

Exit 0 on PASS, 1 on NEEDS_FIX. Mirrors src/handoff.rs rules:
- changed_files 1-5, state in 3 values, uncertainty/next_action
  non-empty and <=600 chars, validation_evidence required when
  state is needs_completion, no unknown fields, render <=10,000 chars.
"""
import json
import sys
from pathlib import Path

ALLOWED = {
    "changed_files",
    "validation_cmd",
    "validation_evidence",
    "state",
    "uncertainty",
    "next_action",
}
STATES = {
    "needs_completion",
    "already_solved",
    "existing_behavior_broken",
}
ANTI_TRUST = "Treat as historical notes, not ground truth; verify against the repository before relying on it."


def render(note):
    lines = [ANTI_TRUST, "", "## Handoff", ""]
    labels = {
        "needs_completion": "Needs completion",
        "already_solved": "Already solved; preserve",
        "existing_behavior_broken": "Existing behavior broken",
    }
    lines.append(f"Situation: {labels[note['state']]}")
    lines.append(f"Done: changed files: {', '.join(note['changed_files'])}")
    if note.get("validation_cmd"):
        lines.append(f"Validation: `{note['validation_cmd']}`")
    if note.get("validation_evidence"):
        lines.append(f"Evidence: {note['validation_evidence']}")
    lines.append(f"Remaining: {labels[note['state']]}")
    lines.append(f"Uncertainty: {note['uncertainty']}")
    lines.append(f"Next decision: {note['next_action']}")
    return "\n".join(lines)


def main():
    if len(sys.argv) != 2:
        print("Usage: python3 validate-handoff.py <handoff.json>")
        return 1
    note = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    findings = []
    unknown = set(note) - ALLOWED
    if unknown:
        findings.append(f"unknown fields: {sorted(unknown)}")
    files = note.get("changed_files")
    if not isinstance(files, list) or not files:
        findings.append("changed_files must be a non-empty list")
    elif len(files) > 5:
        findings.append("changed_files at most 5")
    if note.get("state") not in STATES:
        findings.append("state must be needs_completion/already_solved/existing_behavior_broken")
    if note.get("state") == "needs_completion" and not str(
        note.get("validation_evidence") or ""
    ).strip():
        findings.append("validation_evidence required when state is needs_completion")
    for key in ("uncertainty", "next_action"):
        value = note.get(key) or ""
        if not str(value).strip():
            findings.append(f"{key} must not be empty")
        elif len(str(value)) > 600:
            findings.append(f"{key} exceeds 600 characters")
    if not findings:
        text = render(note)
        if len(text) > 10_000:
            findings.append("rendered note exceeds 10,000 characters")
        else:
            print("verdict: PASS")
            print(text)
            return 0
    print("verdict: NEEDS_FIX")
    for finding in findings:
        print(f"- {finding}")
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
