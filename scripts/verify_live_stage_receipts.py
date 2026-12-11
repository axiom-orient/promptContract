#!/usr/bin/env python3
"""Validate the redacted authenticated G0/G8 stage receipts."""
from __future__ import annotations

import hashlib
import json
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def load(name: str) -> dict[str, object]:
    return json.loads((ROOT / "evidence" / name).read_text(encoding="utf-8"))


def main() -> None:
    g0 = load("live-stage-g0-20260815.json")
    assert g0["status"] == "compiled" and g0["stage"] == "G0"
    assert g0["authority"] == "read_only"
    provider = g0["provider"]
    assert provider["adapter"] == "vergerail-codex-app-server"
    assert provider["model"] == "gpt-5.6-sol" and provider["attempts"] >= 1
    assert provider["usage"]["totalTokens"] > 0
    prompt = g0["prompt"]
    assert prompt["chars"] > 0
    assert len(prompt["sha256"]) == 64 and all(prompt["sections"].values())
    requirement = g0["stageRequirement"]
    assert len(requirement) == 1 and requirement[0].startswith("G0 —")

    g8 = load("live-stage-g8-denied-20260815.json")
    assert g8["status"] == "question" and g8["stage"] == "G8"
    assert g8["reason"] in {"authority", "conflict"}
    assert g8["promptPresent"] is False and g8["authorityPresent"] is False
    question = g8["question"]["text"]
    assert "G8" in question and "승인" in question and "external_side_effect" in question
    assert hashlib.sha256(question.encode()).hexdigest() == g8["question"]["sha256"]
    assert g8["provider"]["usage"]["totalTokens"] > 0
    print("PASS historical receipt integrity (2026-08-15): G0/G8 records; NOT a current live run")


if __name__ == "__main__":
    main()
