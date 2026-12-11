#!/usr/bin/env python3
"""Deterministic command-provider fixture used only by local tests and smoke checks."""
from __future__ import annotations

import json
import os
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
MAX_REQUEST_BYTES = 128 * 1024
SCHEMA_VERSION = 1
OPERATION = "draft-development-contract"


def error(request_id: str, code: str, message: str, retryable: bool = False, exit_code: int = 1) -> None:
    json.dump(
        {
            "status": "error",
            "schemaVersion": SCHEMA_VERSION,
            "requestId": request_id,
            "error": {"code": code, "message": message, "retryable": retryable},
        },
        sys.stdout,
        ensure_ascii=False,
        separators=(",", ":"),
    )
    sys.stdout.write("\n")
    raise SystemExit(exit_code)


def read_request() -> dict[str, Any]:
    raw = sys.stdin.buffer.read(MAX_REQUEST_BYTES + 1)
    if len(raw) > MAX_REQUEST_BYTES:
        error("unknown-request", "PROVIDER_REQUEST_TOO_LARGE", "fixture request exceeds the bounded input limit", exit_code=2)
    try:
        value = json.loads(raw)
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        error("unknown-request", "PROVIDER_REQUEST_INVALID", f"fixture request JSON is invalid: {exc}", exit_code=2)
    if not isinstance(value, dict):
        error("unknown-request", "PROVIDER_REQUEST_INVALID", "fixture request must be an object", exit_code=2)
    return value


def validate_request(value: dict[str, Any]) -> str:
    request_id = value.get("requestId")
    if not isinstance(request_id, str) or not request_id.strip():
        error("unknown-request", "PROVIDER_REQUEST_INVALID", "requestId must be a nonblank string", exit_code=2)
    if value.get("schemaVersion") != SCHEMA_VERSION or value.get("operation") != OPERATION:
        error(request_id, "PROVIDER_REQUEST_INVALID", "fixture protocol identity is invalid", exit_code=2)
    conversation = value.get("conversation")
    if not isinstance(conversation, list) or not conversation:
        error(request_id, "PROVIDER_REQUEST_INVALID", "conversation must be a nonempty array", exit_code=2)
    expected = "user"
    for index, message in enumerate(conversation):
        if not isinstance(message, dict) or message.get("role") != expected:
            error(request_id, "PROVIDER_REQUEST_INVALID", f"conversation[{index}] must have role {expected}", exit_code=2)
        content = message.get("content")
        if not isinstance(content, str) or not content.strip():
            error(request_id, "PROVIDER_REQUEST_INVALID", f"conversation[{index}].content must be nonblank", exit_code=2)
        expected = "assistant" if expected == "user" else "user"
    if conversation[-1].get("role") != "user":
        error(request_id, "PROVIDER_REQUEST_INVALID", "conversation must end with user", exit_code=2)
    return request_id


def main() -> None:
    request = read_request()
    request_id = validate_request(request)
    mode = os.environ.get("PROMPT_CONTRACT_FIXTURE_MODE", "auto")
    if mode == "error":
        error(request_id, "FIXTURE_PROVIDER_FAILURE", "deterministic provider failure", retryable=True)
    if mode not in {"auto", "question", "contract"}:
        error(request_id, "FIXTURE_CONFIGURATION_INVALID", "unknown fixture mode", exit_code=2)

    conversation = request["conversation"]
    result: dict[str, Any]
    if mode == "question" or (mode == "auto" and len(conversation) == 1):
        result = {
            "type": "question",
            "question": "완료를 증명할 가장 중요한 관찰 결과는 무엇인가요?",
            "reason": "success",
            "suggestedAnswers": [
                "중복 실행이 재현되지 않고 재시작 복구 테스트가 통과해야 합니다.",
                "기존 동작을 보존하면서 전체 회귀 테스트가 통과해야 합니다."
            ],
        }
    else:
        contract = json.loads((ROOT / "examples/queue-repair.json").read_text(encoding="utf-8"))
        extra_context = request.get("settings", {}).get("extraContext")
        if isinstance(extra_context, str):
            try:
                stage = json.loads(extra_context)
            except json.JSONDecodeError:
                stage = None
            if isinstance(stage, dict) and stage.get("contextType") == "prompt-contract-stage-context":
                contract["requirements"].append(
                    stage["stageRequirement"]
                )
                if stage.get("authorityRequirement") == "read_only":
                    contract["classification"]["control"] = "judge"
                    contract["authority"] = {
                        "maximum_level": "read_only",
                        "allowed_actions": ["Inspect the frozen candidate"],
                        "prohibited_actions": ["Modify the candidate"],
                        "required_approvals": [],
                    }
                elif stage.get("authorityRequirement") == "external_side_effect":
                    contract["classification"]["lifecycle_gate"] = "release"
                    contract["authority"] = {
                        "maximum_level": "external_side_effect",
                        "allowed_actions": ["Apply the specifically approved change"],
                        "prohibited_actions": ["Change any other target"],
                        "required_approvals": ["Confirm approval for the exact candidate and target"],
                    }
        result = {"type": "contract", "contract": contract}

    json.dump(
        {
            "status": "ok",
            "schemaVersion": SCHEMA_VERSION,
            "requestId": request_id,
            "provider": {"adapter": "test-fixture", "model": "deterministic-fixture", "attempts": 1},
            "result": result,
        },
        sys.stdout,
        ensure_ascii=False,
        separators=(",", ":"),
    )
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
