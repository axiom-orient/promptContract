#!/usr/bin/env python3
"""Evaluate authenticated provider quality and deterministic prompt quality cases."""
from __future__ import annotations

import json
from pathlib import Path
import re
import subprocess
import sys
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
SHARED_H2_HEADINGS = ("## Context", "## Guidance", "## Done")
PROFILE_H2_HEADINGS = ("## Target strategy", "## Case focus")
BANNED_PROMPT_MARKERS = (
    "## Outcome",
    "## Scope and evidence",
    "## Work",
    "## Verification",
    "## Response",
    "Decision lenses",
    "- Question:",
    "Completion states:",
)
REGISTRY_SOURCE = ROOT / "src/mental_models.rs"
MENTAL_MODEL_NAMES = dict(re.findall(
    r'^\s*id: "([a-z0-9-]+)",\n\s*source: "[^"\n]+",\n\s*name: "([^"\n]+)",',
    REGISTRY_SOURCE.read_text(encoding="utf-8"),
    re.MULTILINE,
))
QUALITY_CASES: dict[str, tuple[str, tuple[str, ...]]] = {
    "repository-completion": (
        "examples/quality/repository-completion.json",
        ("root cause", "same candidate", "unknown"),
    ),
    "implementation": (
        "examples/quality/implementation.json",
        ("public contract", "regression", "restart"),
    ),
    "review": (
        "examples/quality/review.json",
        ("findings", "security", "candidate"),
    ),
}
REPOSITORY_EVIDENCE_TOKENS = (
    "source",
    "config",
    "repository",
    "code",
    "file",
    "diff",
    "소스",
    "설정",
    "저장소",
    "코드",
    "파일",
)
RUNTIME_TEST_EVIDENCE_TOKENS = (
    "runtime",
    "test",
    "log",
    "observation",
    "실행",
    "테스트",
    "로그",
    "관찰",
)


def fail(message: str) -> None:
    raise AssertionError(message)


def require(condition: bool, message: str) -> None:
    if not condition:
        fail(message)


def strings(value: Any) -> list[str]:
    if not isinstance(value, list):
        return []
    return [item for item in value if isinstance(item, str)]


def joined(values: list[str]) -> str:
    return "\n".join(values)


def require_tokens(value: str, tokens: tuple[str, ...] | list[str], message: str) -> None:
    missing = [token for token in tokens if token.lower() not in value.lower()]
    require(not missing, f"{message}: {', '.join(missing)}")


def require_any_token(value: str, tokens: tuple[str, ...], message: str) -> None:
    normalized = value.lower()
    require(any(token.lower() in normalized for token in tokens), message)


def require_authenticated_evidence(contract: dict[str, Any]) -> None:
    evidence = joined(strings(contract.get("source_of_truth")))
    require_any_token(
        evidence,
        REPOSITORY_EVIDENCE_TOKENS,
        "repository source/config evidence is absent",
    )
    require_any_token(
        evidence,
        RUNTIME_TEST_EVIDENCE_TOKENS,
        "runtime/test evidence is absent",
    )


def require_prompt_shape(contract: dict[str, Any], prompt: str, label: str) -> None:
    require(prompt.startswith("# Goal\n"), f"{label}: prompt must start with # Goal")
    task = contract.get("task")
    require(isinstance(task, str) and task.strip(), f"{label}: task is missing")
    lines = prompt.splitlines()
    require(len(lines) >= 2 and lines[1] == task, f"{label}: task was not preserved after # Goal")
    headings = tuple(line for line in lines if line.startswith("## "))
    require(
        headings in (PROFILE_H2_HEADINGS + SHARED_H2_HEADINGS,
                     ("## Target strategy", "## Observable workflow") + SHARED_H2_HEADINGS),
        f"{label}: expected target/case and shared contract H2 headings, found {headings}",
    )
    for marker in BANNED_PROMPT_MARKERS:
        require(marker not in prompt, f"{label}: banned prompt marker remains: {marker}")

    models = contract.get("mental_models")
    require(
        isinstance(models, list) and 0 <= len(models) <= 5,
        f"{label}: Mental Models must respect the canonical zero-to-five bound",
    )
    for index, model in enumerate(models):
        require(isinstance(model, dict), f"{label}: mental model {index} is not an object")
        model_id = str(model.get("id", "")).strip()
        require(model_id in MENTAL_MODEL_NAMES, f"{label}: mental model {index} id is unknown")
        require(str(model.get("lens", "")).strip(), f"{label}: mental model {index} question is missing")
        decision = " ".join(str(model.get("decision", "")).split())
        require(decision, f"{label}: mental model {index} governed decision is missing")
        lens = " ".join(str(model.get("lens", "")).split())
        expected = f"- {MENTAL_MODEL_NAMES[model_id]} — lens: {lens}; decision: {decision}"
        require(expected in prompt, f"{label}: mental model {index} imperative behavior is missing")
        require(lens in prompt, f"{label}: mental model {index} lens was lost")
    require(prompt.count("Mental models:") == (1 if models else 0), f"{label}: Mental Model block is missing or duplicated")

    require_tokens(
        prompt,
        ("Failure/recovery:", "Evidence:", "NOT PROVEN"),
        f"{label}: required contract concepts are incomplete",
    )
    require(prompt.count("Response:") == 1, f"{label}: response guidance is duplicated")
    require(prompt.count("Evidence rule:") <= 1, f"{label}: evidence boilerplate is duplicated")
    require(prompt.count("Failure handling:") <= 1, f"{label}: failure boilerplate is duplicated")


def evaluate_deterministic_case(binary: Path, label: str, relative_path: str, tokens: tuple[str, ...]) -> None:
    path = ROOT / relative_path
    result = subprocess.run(
        [str(binary), "compile", str(path), "--json"],
        capture_output=True,
        text=True,
        check=False,
        timeout=30,
    )
    require(result.returncode == 0, f"{label}: compiler failed: {result.stderr.strip()}")
    body = json.loads(result.stdout)
    require(body.get("status") == "valid", f"{label}: deterministic contract is not valid")
    prompt = body.get("prompt")
    require(isinstance(prompt, str), f"{label}: prompt is missing")
    metadata = body.get("metadata")
    require(isinstance(metadata, dict), f"{label}: compiler metadata is missing")
    contract = metadata.get("request")
    require(isinstance(contract, dict), f"{label}: canonical request is missing from metadata")
    require_prompt_shape(contract, prompt, label)
    require_tokens(json.dumps(contract, ensure_ascii=False) + "\n" + prompt, tokens, f"{label}: task concepts are incomplete")
    print(
        f"PASS deterministic prompt quality: case={label} chars={len(prompt)} "
        f"h2={sum(line.startswith('## ') for line in prompt.splitlines())} "
        f"mental_models={len(contract['mental_models'])}"
    )


def run_deterministic(arguments: list[str]) -> int:
    if len(arguments) > 1:
        print("usage: prompt_quality_eval.py --deterministic [PROMPT_CONTRACT_BINARY]", file=sys.stderr)
        return 64
    if arguments:
        binary = Path(arguments[0])
    else:
        candidates = [ROOT / "target/release/prompt-contract", ROOT / "target/debug/prompt-contract"]
        binary = next((candidate for candidate in candidates if candidate.exists()), candidates[0])
    require(binary.is_file(), f"deterministic compiler not found: {binary}")
    for label, (path, tokens) in QUALITY_CASES.items():
        evaluate_deterministic_case(binary, label, path, tokens)
    return 0


def run_authenticated(response: dict[str, Any]) -> int:
    require(response.get("status") == "compiled", "live request did not return a compiled prompt")
    provider = response.get("provider")
    require(isinstance(provider, dict), "provider metadata missing")
    require(
        provider.get("adapter") == "vergerail-codex-app-server",
        f"provider adapter is not authenticated Vergerail: {provider.get('adapter')}",
    )
    requested_model = provider.get("model")
    require(
        requested_model == "gpt-5.6-luna",
        f"requested model was not the default gpt-5.6-luna: {requested_model}",
    )
    usage = provider.get("usage")
    require(
        isinstance(usage, dict) and isinstance(usage.get("totalTokens"), int) and usage["totalTokens"] > 0,
        "authenticated provider token usage was not observed",
    )

    contract = response.get("contract")
    prompt = response.get("prompt")
    require(isinstance(contract, dict), "compiled contract missing")
    require(isinstance(prompt, str), "compiled Markdown prompt missing")
    require_prompt_shape(contract, prompt, "authenticated response")

    task = contract.get("task")
    require(isinstance(task, str) and "promptContract" in task, "task does not preserve the named repository")
    stages = joined(strings(contract.get("work_items")) + strings(contract.get("deliverables")))
    require_tokens(stages, ("분석", "개선", "검토"), "analysis → improvement → review stages are incomplete")
    scope = joined(strings(contract.get("scope")) + strings(contract.get("requirements")))
    require_tokens(scope, ("CLI", "MCP", "UI", "Vergerail"), "required product surfaces are missing from scope")
    verification = joined(strings(contract.get("verification")))
    require_tokens(
        verification,
        ("cargo build --release --locked", "cargo test --locked", "CLI", "MCP", "UI", "Vergerail"),
        "verification is not executable across required surfaces",
    )
    failures = joined(strings(contract.get("failure_scenarios")))
    require(any(token in failures for token in ("오류", "실패")), "provider failure behavior is not covered")
    require(any(token in failures for token in ("재시작", "복구")), "restart or recovery behavior is not covered")
    require_authenticated_evidence(contract)
    response_rules = joined(strings(contract.get("response_requirements")))
    require_tokens(response_rules, ("사실", "추론", "미확인"), "evidence confidence labels are incomplete")
    searchable = json.dumps(contract, ensure_ascii=False) + "\n" + prompt
    require("파일 기반 작업 큐의 중복 실행" not in searchable, "unrelated queue fixture leaked into the live result")
    require("Implement and Verify the Approved Product Slice" not in prompt, "generic title remains")
    artifacts = contract.get("input_artifacts")
    require(isinstance(artifacts, list) and any(item.get("path") == "." for item in artifacts if isinstance(item, dict)), "repository root is not an input artifact")
    authority = contract.get("authority")
    require(isinstance(authority, dict) and authority.get("maximum_level") == "external_side_effect", "provider-call authority was not preserved")
    print(f"PASS recorded response-content checks (not independent authentication proof): requested_model={requested_model} chars={len(prompt)} mental_models={len(contract['mental_models'])}")
    return 0


def main() -> int:
    if len(sys.argv) >= 2 and sys.argv[1] == "--deterministic":
        return run_deterministic(sys.argv[2:])
    if len(sys.argv) > 2:
        print("usage: prompt_quality_eval.py [DRAFT_RESPONSE.json] | --deterministic [PROMPT_CONTRACT_BINARY]", file=sys.stderr)
        return 64
    if len(sys.argv) == 2:
        with Path(sys.argv[1]).open(encoding="utf-8") as response_file:
            response = json.load(response_file)
    else:
        response = json.load(sys.stdin)
    return run_authenticated(response)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, json.JSONDecodeError, OSError, subprocess.SubprocessError) as error:
        print(f"FAIL prompt quality: {error}", file=sys.stderr)
        raise SystemExit(1)
