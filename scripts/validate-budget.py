#!/usr/bin/env python3
"""Mirror validator for PR 2 context budget, no cargo needed.

Usage:
    python3 validate-budget.py examples/budget-pass.json
    python3 validate-budget.py --oversize

Exit 0 on PASS, 1 on NEEDS_FIX. Mirrors src/budget.rs rules:
- context_budget_tokens required, > 0; reserve_output_tokens
  required, < budget; no unknown fields; token estimate is
  ceil(chars / 4); rendered prompt must fit budget minus reserve;
  the tail alone must fit too; on overflow the verdict is
  CONTEXT_BUDGET_EXCEEDED and no truncated prompt is produced.
"""
import json
import math
import sys
from pathlib import Path

ALLOWED = {"context_budget_tokens", "reserve_output_tokens"}
BUDGET_EXCEEDED = "CONTEXT_BUDGET_EXCEEDED"


def estimate_tokens(text):
    return math.ceil(len(text) / 4)


def check(doc):
    findings = []
    budget = doc.get("context_budget")
    if not isinstance(budget, dict):
        return ["context_budget is required and must be an object"]
    unknown = set(budget) - ALLOWED
    if unknown:
        findings.append(f"unknown fields: {sorted(unknown)}")
    total = budget.get("context_budget_tokens")
    reserve = budget.get("reserve_output_tokens")
    if not isinstance(total, int) or isinstance(total, bool) or total <= 0:
        findings.append("context_budget_tokens must be an integer > 0")
    if not isinstance(reserve, int) or isinstance(reserve, bool) or reserve < 0:
        findings.append("reserve_output_tokens must be an integer >= 0")
    if findings:
        return findings
    if reserve >= total:
        findings.append("reserve_output_tokens must be less than context_budget_tokens")
        return findings
    available = total - reserve
    rendered = doc.get("rendered_prompt", "")
    tail = doc.get("tail", "")
    if estimate_tokens(tail) > available:
        findings.append(
            f"{BUDGET_EXCEEDED}: tail alone is {estimate_tokens(tail)} tokens, "
            f"budget allows {available}"
        )
    elif estimate_tokens(rendered) > available:
        findings.append(
            f"{BUDGET_EXCEEDED}: rendered prompt is {estimate_tokens(rendered)} tokens, "
            f"budget allows {available} (budget {total} minus reserve {reserve})"
        )
    return findings


def main():
    if len(sys.argv) == 2 and sys.argv[1] == "--oversize":
        doc = {
            "context_budget": {
                "context_budget_tokens": 1000,
                "reserve_output_tokens": 200,
            },
            "rendered_prompt": "x" * 200_000,
            "tail": "Last decision: keep it.",
        }
        findings = check(doc)
        if findings and BUDGET_EXCEEDED in findings[0]:
            print("verdict: PASS (oversize correctly refused)")
            print(f"- {findings[0]}")
            print("- no truncated prompt produced")
            return 0
        print("verdict: NEEDS_FIX (oversize fixture must fail with "
              f"{BUDGET_EXCEEDED})")
        for finding in findings:
            print(f"- {finding}")
        return 1
    if len(sys.argv) != 2:
        print("Usage: python3 validate-budget.py <budget.json> | --oversize")
        return 1
    doc = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    findings = check(doc)
    if findings:
        print("verdict: NEEDS_FIX")
        for finding in findings:
            print(f"- {finding}")
        return 1
    available = (
        doc["context_budget"]["context_budget_tokens"]
        - doc["context_budget"]["reserve_output_tokens"]
    )
    print("verdict: PASS")
    print(
        f"rendered prompt is {estimate_tokens(doc.get('rendered_prompt', ''))} "
        f"tokens, budget allows {available}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
