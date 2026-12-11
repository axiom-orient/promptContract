#!/usr/bin/env python3
from __future__ import annotations

import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "scripts/provider_fixture.py"
REQUEST = ROOT / "examples/provider-request.json"


def fail(message: str) -> None:
    raise AssertionError(message)


def run(request: dict[str, Any], mode: str = "auto") -> tuple[subprocess.CompletedProcess[bytes], dict[str, Any]]:
    environment = os.environ.copy()
    environment["PROMPT_CONTRACT_FIXTURE_MODE"] = mode
    process = subprocess.run(
        [sys.executable, str(FIXTURE)],
        input=(json.dumps(request, ensure_ascii=False) + "\n").encode(),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=environment,
        check=False,
        timeout=10,
    )
    try:
        body = json.loads(process.stdout)
    except json.JSONDecodeError as error:
        fail(f"fixture returned invalid JSON: {error}; stderr={process.stderr.decode(errors='replace')!r}")
    if not isinstance(body, dict):
        fail("fixture envelope must be an object")
    return process, body


def main() -> int:
    request = json.loads(REQUEST.read_text(encoding="utf-8"))

    process, question = run(request)
    if process.returncode != 0 or question.get("status") != "ok":
        fail(f"question flow failed: exit={process.returncode} body={question!r}")
    result = question.get("result")
    if not isinstance(result, dict) or result.get("type") != "question":
        fail("first fixture turn must return one clarification question")
    suggestions = result.get("suggestedAnswers")
    if not isinstance(suggestions, list) or not suggestions:
        fail("question fixture must expose bounded suggested answers")

    request["conversation"].extend([
        {"role": "assistant", "content": result["question"]},
        {"role": "user", "content": suggestions[0]},
    ])
    process, compiled = run(request)
    if process.returncode != 0 or compiled.get("status") != "ok":
        fail(f"contract flow failed: exit={process.returncode} body={compiled!r}")
    contract_result = compiled.get("result")
    if not isinstance(contract_result, dict) or contract_result.get("type") != "contract":
        fail("second fixture turn must return a contract")
    expected = json.loads((ROOT / "examples/queue-repair.json").read_text(encoding="utf-8"))
    if contract_result.get("contract") != expected:
        fail("fixture contract drifted from the canonical example")

    process, failure = run(request, "error")
    if process.returncode == 0 or failure.get("status") != "error":
        fail("explicit provider failure must use a nonzero exit and error envelope")
    if failure.get("error", {}).get("code") != "FIXTURE_PROVIDER_FAILURE":
        fail("provider failure code drifted")

    invalid = dict(request)
    invalid["operation"] = "unknown"
    process, failure = run(invalid)
    if process.returncode != 2 or failure.get("error", {}).get("code") != "PROVIDER_REQUEST_INVALID":
        fail("invalid request must fail before provider work")

    print("PASS provider fixture: question → contract, explicit failure, invalid-request boundary")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"FAIL provider fixture: {error}", file=sys.stderr)
        raise SystemExit(1)
