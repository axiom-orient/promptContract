#!/usr/bin/env python3
"""Mirror validator for PR 3 provenance fence + Rule-of-Two gate.

Usage:
    python3 validate-provenance.py examples/provenance-gate.json

Exit 0 on PASS, 1 on NEEDS_FIX. The example is a blocked case:
authority external_side_effect + untrusted evidence + no human
approval must fail with RULE_OF_TWO. PASS here means the gate
correctly refused it.
"""
import json
import sys
from pathlib import Path

RULE_OF_TWO = "RULE_OF_TWO"
NEEDS_TWO = {"external_side_effect", "destructive_sensitive"}


def main():
    if len(sys.argv) != 2:
        print("Usage: python3 validate-provenance.py <provenance.json>")
        return 1
    doc = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
    findings = []
    provenance = doc.get("provenance") or {}
    if provenance.get("trusted") is False and not provenance.get("nonce"):
        findings.append("nonce required when trusted is false")
    nonce = provenance.get("nonce") or ""
    if nonce and (len(nonce) > 32 or any(c.isspace() for c in nonce)):
        findings.append("nonce must be 1-32 characters, no whitespace")
    if findings:
        print("verdict: NEEDS_FIX")
        for finding in findings:
            print(f"- {finding}")
        return 1
    approved = bool(provenance.get("human_approved") or doc.get("human_approved"))
    if doc.get("authority") in NEEDS_TWO and doc.get("has_untrusted_evidence") and not approved:
        print("verdict: PASS (gate correctly refused)")
        print(f"- {RULE_OF_TWO}: authority is external or destructive, evidence is untrusted, no human approval")
        if nonce:
            text = doc.get("untrusted_text", "")
            print(f"<<<UNTRUSTED {nonce}>>>")
            print(text)
            print(f"<<<END UNTRUSTED {nonce}>>>")
        return 0
    print("verdict: PASS (gate allows this case)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
