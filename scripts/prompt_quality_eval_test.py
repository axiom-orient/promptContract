#!/usr/bin/env python3
"""Recorded-response validator tests; fixtures do not prove authentication or model quality."""
from __future__ import annotations

import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import prompt_quality_eval as evaluator


ROOT = Path(__file__).resolve().parents[1]
EVALUATOR = ROOT / "scripts/prompt_quality_eval.py"


def authenticated_response() -> dict[str, object]:
    task = "Complete and verify the promptContract repository"
    contract: dict[str, object] = {
        "task": task,
        "mental_models": [
            {
                "id": "govuk-evidence-gate",
                "lens": "What repository and runtime evidence proves this completion gate?",
                "decision": "Require repository and runtime evidence before claiming completion.",
            }
        ],
        "work_items": ["저장소를 분석하고 최소 개선 후 독립 검토한다."],
        "deliverables": [],
        "scope": ["CLI, MCP, UI, Vergerail 동작을 확인한다."],
        "requirements": [],
        "verification": [
            "cargo build --release --locked",
            "cargo test --locked",
            "CLI, MCP, UI, Vergerail 경로를 실행한다.",
        ],
        "failure_scenarios": ["provider 오류 시 실패를 보고하고 재시작 또는 복구를 검증한다."],
        "source_of_truth": ["repository configuration", "runtime test observation"],
        "response_requirements": ["사실, 추론, 미확인을 구분한다."],
        "input_artifacts": [{"path": "."}],
        "authority": {"maximum_level": "external_side_effect"},
    }
    prompt = f"""# Goal
{task}

## Target strategy
Consumer: gpt-6-astra. Case: verification.

## Case focus
Check the current candidate against acceptance evidence.

## Context
Repository: Inspect repository evidence.
Scope: CLI, MCP, UI, Vergerail
Authority: external_side_effect

## Guidance
Stage: verify; role: executor; mode: maintainer; risk: r2
Mental models:
- Evidence Before the Next Service Gate — lens: What repository and runtime evidence proves this completion gate?; decision: Require repository and runtime evidence before claiming completion.
Sequence: 저장소를 분석하고 최소 개선 후 독립 검토한다.
Failure/recovery: provider 오류 시 실패를 보고하고 재시작 또는 복구를 검증한다.
Failure handling: reproduce → observe → test the cause → fix within authority → rerun the check and affected regressions.

## Done
Success: CLI, MCP, UI, Vergerail 동작이 같은 candidate에서 검증된다.
Evidence: cargo build --release --locked; cargo test --locked; CLI, MCP, UI, Vergerail 경로를 실행한다.
Evidence rule: Missing or candidate-mismatched evidence is NOT PROVEN.
Response: 사실, 추론, 미확인을 구분한다.
"""
    return {
        "status": "compiled",
        "provider": {
            "adapter": "vergerail-codex-app-server",
            "model": "gpt-5.6-luna",
            "attempts": 1,
            "usage": {"totalTokens": 128},
        },
        "contract": contract,
        "prompt": prompt,
    }


def run_evaluator(response: dict[str, object], path_mode: bool) -> subprocess.CompletedProcess[str]:
    encoded = json.dumps(response, ensure_ascii=False)
    if not path_mode:
        return subprocess.run(
            [sys.executable, str(EVALUATOR)],
            input=encoded,
            capture_output=True,
            text=True,
            check=False,
            timeout=10,
        )
    with tempfile.TemporaryDirectory(prefix="prompt-quality-eval-test-") as directory:
        response_path = Path(directory) / "DRAFT_RESPONSE.json"
        response_path.write_text(encoded, encoding="utf-8")
        return subprocess.run(
            [sys.executable, str(EVALUATOR), str(response_path)],
            capture_output=True,
            text=True,
            check=False,
            timeout=10,
        )


class AuthenticatedInvocationTests(unittest.TestCase):
    def test_authenticated_shape_works_from_optional_path(self) -> None:
        result = run_evaluator(authenticated_response(), path_mode=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("PASS recorded response-content checks", result.stdout)

    def test_authenticated_shape_works_from_stdin(self) -> None:
        result = run_evaluator(authenticated_response(), path_mode=False)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_current_registry_matches_the_schema_and_accepts_agent_native_result(self) -> None:
        schema = json.loads((ROOT / "schemas/contract.schema.json").read_text(encoding="utf-8"))
        ids = schema["properties"]["mental_models"]["items"]["properties"]["id"]["enum"]
        self.assertEqual(set(evaluator.MENTAL_MODEL_NAMES), set(ids))

        response = authenticated_response()
        response["contract"]["mental_models"][0]["id"] = "agent-native-contract"
        response["prompt"] = response["prompt"].replace(
            "Evidence Before the Next Service Gate", "Agent-Native Contract Boundary"
        )
        result = run_evaluator(response, path_mode=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        response["contract"]["mental_models"][0]["id"] = "unregistered-model"
        result = run_evaluator(response, path_mode=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("id is unknown", result.stderr)

    def test_fixture_identity_remains_rejected(self) -> None:
        response = authenticated_response()
        provider = response["provider"]
        assert isinstance(provider, dict)
        provider["adapter"] = "test-fixture"
        result = run_evaluator(response, path_mode=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("not authenticated Vergerail: test-fixture", result.stderr)

    def test_non_default_model_is_rejected(self) -> None:
        response = authenticated_response()
        provider = response["provider"]
        assert isinstance(provider, dict)
        provider["model"] = "gpt-5.6-sol"
        result = run_evaluator(response, path_mode=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("requested model was not the default gpt-5.6-luna", result.stderr)

    def test_lens_and_decision_whitespace_matches_compiler_normalization(self) -> None:
        response = authenticated_response()
        contract = response["contract"]
        assert isinstance(contract, dict)
        models = contract["mental_models"]
        assert isinstance(models, list)
        for key in ("lens", "decision"):
            models[0][key] = str(models[0][key]).replace(" ", "\n  ", 1)
        result = run_evaluator(response, path_mode=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_old_prompt_scaffolding_is_rejected(self) -> None:
        response = authenticated_response()
        response["prompt"] = str(response["prompt"]).replace(
            "## Context", "## Outcome"
        )
        result = run_evaluator(response, path_mode=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("expected target/case and shared contract", result.stderr)


class AuthenticatedEvidenceTests(unittest.TestCase):
    def test_one_repository_and_one_runtime_synonym_are_sufficient(self) -> None:
        for evidence in (["repository", "test"], ["설정", "관찰"]):
            with self.subTest(evidence=evidence):
                evaluator.require_authenticated_evidence({"source_of_truth": evidence})

    def test_repository_evidence_is_required(self) -> None:
        with self.assertRaisesRegex(AssertionError, "repository source/config evidence is absent"):
            evaluator.require_authenticated_evidence({"source_of_truth": ["runtime test observation"]})

    def test_runtime_or_test_evidence_is_required(self) -> None:
        with self.assertRaisesRegex(AssertionError, "runtime/test evidence is absent"):
            evaluator.require_authenticated_evidence({"source_of_truth": ["repository configuration"]})


if __name__ == "__main__":
    unittest.main()
