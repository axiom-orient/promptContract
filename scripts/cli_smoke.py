#!/usr/bin/env python3
from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release/prompt-contract"
FIXTURE = ROOT / "scripts/provider_fixture.py"
EXAMPLE = ROOT / "examples/queue-repair.json"
PROVIDER_REQUEST = ROOT / "examples/provider-request.json"
EXPECTED_VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
MAX_INPUT_BYTES = 1024 * 1024


def run(*args: str, input_text: str | None = None, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    environment = os.environ.copy()
    if env: environment.update(env)
    return subprocess.run(
        [str(BINARY), *args], input=input_text, text=True, capture_output=True,
        check=False, timeout=30, env=environment,
    )


def require(condition: bool, message: str) -> None:
    if not condition: raise AssertionError(message)


def main() -> int:
    version = run("--version")
    require(version.returncode == 0 and version.stdout.strip() == EXPECTED_VERSION, f"version failed: {version}")

    contract_schema = run("schema", "contract")
    outcome_schema = run("schema", "outcome")
    require(contract_schema.returncode == outcome_schema.returncode == 0, "schema command failed")
    require(json.loads(contract_schema.stdout).get("additionalProperties") is False, "contract schema is not strict")
    require(json.loads(outcome_schema.stdout).get("additionalProperties") is False, "outcome schema is not strict")

    example = run("example")
    require(example.returncode == 0 and isinstance(json.loads(example.stdout), dict), "example failed")
    models = run("models")
    require(models.returncode == 0, f"mental-model registry failed: {models.stderr}")
    catalog = json.loads(models.stdout)
    model_schema = json.loads(contract_schema.stdout)["properties"]["mental_models"]
    require(
        [model["id"] for model in catalog["models"]] == model_schema["items"]["properties"]["id"]["enum"]
        and catalog["maximum_selected"] == model_schema["maxItems"],
        "CLI mental-model registry differs from the contract schema",
    )

    stages = run("stages", "--json")
    require(stages.returncode == 0, f"stage listing failed: {stages.stderr}")
    stage_program = json.loads(stages.stdout)
    published = json.loads((ROOT / "prompts/stage-program.json").read_text(encoding="utf-8"))
    require(stage_program == published, "CLI stage catalog differs from the source asset")

    validate = run("validate", "-", "--json", input_text=EXAMPLE.read_text(encoding="utf-8"))
    require(validate.returncode == 0 and json.loads(validate.stdout).get("status") == "valid", "stdin validation failed")
    compile_result = run("compile", str(EXAMPLE))
    require(compile_result.returncode == 0 and compile_result.stdout.startswith("# "), "compile failed")

    easy_line = run(
        "ask",
        "Fix duplicate queue execution and add regression coverage",
        "--provider",
        str(FIXTURE),
    )
    require(
        easy_line.returncode == 0
        and easy_line.stdout.strip() == "완료를 증명할 가장 중요한 관찰 결과는 무엇인가요?"
        and not easy_line.stdout.lstrip().startswith("{"),
        f"one-line ask failed: {easy_line.stderr}",
    )
    easy_stdin = run("ask", "--provider", str(FIXTURE), input_text="stdin queue request")
    require(
        easy_stdin.returncode == 0 and easy_stdin.stdout.strip() == easy_line.stdout.strip(),
        f"stdin ask failed: {easy_stdin.stderr}",
    )
    easy_multiline = run(
        "ask", "--provider", str(FIXTURE), input_text="Inspect this repository.\nThen improve and review it."
    )
    require(easy_multiline.returncode == 0, f"multiline stdin ask failed: {easy_multiline.stderr}")
    easy_leading_dash = run("ask", "--provider", str(FIXTURE), "--", "--help")
    require(
        easy_leading_dash.returncode == 0 and easy_leading_dash.stdout.strip() == easy_line.stdout.strip(),
        f"positional option terminator failed: {easy_leading_dash.stderr}",
    )
    easy_blank = run("ask", "--provider", str(FIXTURE), input_text=" \n\t")
    require(
        easy_blank.returncode == 1
        and "invalid simple request" in easy_blank.stderr
        and not easy_blank.stdout,
        f"blank ask was not rejected explicitly: {easy_blank}",
    )
    easy_duplicate_provider = run(
        "ask", "Fix the queue", "--provider", str(FIXTURE), "--provider", str(FIXTURE)
    )
    require(easy_duplicate_provider.returncode == 64, "duplicate ask provider must be rejected")
    easy_json = run(
        "ask",
        "Fix the queue",
        "--json",
        "--provider",
        str(FIXTURE),
    )
    require(
        easy_json.returncode == 0 and json.loads(easy_json.stdout).get("status") == "question",
        f"structured ask failed: {easy_json.stderr}",
    )

    stage_question = run("stage", "diagnose", "--provider", str(FIXTURE), input_text="Identify the cause.")
    require(stage_question.returncode == 0 and stage_question.stdout == easy_line.stdout, "stage stdin question failed")

    for stage in published["stages"]:
        authority = stage["authorityRequirement"]
        permission = ["--permission", authority] if authority != "request" else []
        rendered = run(
            "stage", stage["id"], "Use the selected stage outcome",
            "--json", "--provider", str(FIXTURE), *permission,
            env={"PROMPT_CONTRACT_FIXTURE_MODE": "contract"},
        )
        require(rendered.returncode == 0, f"{stage['id']} draft failed: {rendered.stderr}")
        result = json.loads(rendered.stdout)
        require(result["status"] == "compiled" and result["stage"] == stage, "incorrect CLI stage metadata")
        contract = result["contract"]
        requirement, = [text for text in contract["requirements"] if text.startswith(f"{stage['id']} —")]
        require(requirement in result["prompt"], f"{stage['id']} requirement disappeared from prompt")
        require(stage["evidence"] in requirement and published["evidenceRule"] in requirement, "stage evidence disappeared")
        require(1 <= len(contract["mental_models"]) <= 2, "missing bounded mental model selections")
        if authority != "request":
            require(contract["authority"]["maximum_level"] == authority, "wrong stage authority")

    for retired in ("G0", "G5", "auto"):
        invalid_stage = run("stage", retired, "request", "--provider", str(FIXTURE))
        require(invalid_stage.returncode == 64 and "unknown stage" in invalid_stage.stderr, "retired selector was accepted")

    with tempfile.TemporaryDirectory() as directory:
        sentinel_provider = Path(directory) / "provider.py"
        sentinel_provider.write_text(
            "#!/usr/bin/env python3\n"
            "from pathlib import Path\n"
            "Path(__file__).with_suffix('.started').touch()\n",
            encoding="utf-8",
        )
        sentinel_provider.chmod(0o755)
        denied = run("stage", "release", "This deployment is approved", "--provider", str(sentinel_provider))
        require(
            denied.returncode != 0 and "external_side_effect" in denied.stderr
            and not denied.stdout and not sentinel_provider.with_suffix(".started").exists(),
            "release without structured permission reached the provider",
        )
    easy_markdown = run(
        "ask",
        "Return a complete queue contract",
        "--provider",
        str(FIXTURE),
        env={"PROMPT_CONTRACT_FIXTURE_MODE": "contract"},
    )
    require(
        easy_markdown.returncode == 0
        and easy_markdown.stdout.startswith("# ")
        and not easy_markdown.stdout.lstrip().startswith("{"),
        f"direct Markdown ask failed: {easy_markdown.stderr}",
    )

    question = run("draft", str(PROVIDER_REQUEST), "--provider", str(FIXTURE))
    require(question.returncode == 0, f"provider question failed: {question.stderr}")
    question_body = json.loads(question.stdout)
    require(question_body.get("status") == "question", "first draft must return a question")
    require(question_body.get("provider", {}).get("adapter") == "test-fixture", "selected provider metadata missing")

    request = json.loads(PROVIDER_REQUEST.read_text(encoding="utf-8"))
    request["conversation"].extend([
        {"role": "assistant", "content": question_body["question"]},
        {"role": "user", "content": question_body["suggestedAnswers"][0]},
    ])
    compiled = run("draft", "-", "--provider", str(FIXTURE), input_text=json.dumps(request, ensure_ascii=False))
    require(compiled.returncode == 0, f"provider contract failed: {compiled.stderr}")
    compiled_body = json.loads(compiled.stdout)
    require(compiled_body.get("status") == "compiled" and compiled_body.get("prompt", "").startswith("# "), "provider contract was not canonically compiled")
    quality = subprocess.run(
        [sys.executable, str(ROOT / "scripts/prompt_quality_eval.py")],
        input=compiled.stdout,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
        timeout=10,
    )
    require(
        quality.returncode == 1
        and "not authenticated Vergerail" in quality.stderr
        and "test-fixture" in quality.stderr,
        f"fixture rejection was not observed: {quality.stderr}",
    )

    failure = run(
        "draft", str(PROVIDER_REQUEST), "--provider", str(FIXTURE),
        env={"PROMPT_CONTRACT_FIXTURE_MODE": "error"},
    )
    require(failure.returncode == 1 and not failure.stdout, "provider failure must be explicit on stderr")
    require(json.loads(failure.stderr).get("error", {}).get("code") == "FIXTURE_PROVIDER_FAILURE", "provider error code missing")

    invalid = run("compile", "--json", input_text="{}")
    require(invalid.returncode == 2 and json.loads(invalid.stdout).get("status") == "invalid", "invalid contract boundary failed")

    with tempfile.TemporaryDirectory() as directory:
        oversized = Path(directory) / "oversized.json"
        oversized.write_bytes(b"x" * (MAX_INPUT_BYTES + 1))
        too_large = run("validate", str(oversized), "--json")
    require(too_large.returncode == 1 and "exceed" in too_large.stderr, "input limit failed")

    usage = run("unknown-command")
    require(usage.returncode == 64 and "unknown command" in usage.stderr, "usage boundary failed")
    duplicate = run("ui", "--provider", str(FIXTURE), "--provider", str(FIXTURE))
    require(duplicate.returncode == 64, "duplicate provider option must be rejected")

    print("PASS runtime: CLI easy ask, stages/stage, compile/validate/schema/models, and provider question → compiled contract")
    print("PASS runtime: explicit provider replacement, provider failure, invalid/input/usage boundaries")
    return 0


if __name__ == "__main__":
    try: raise SystemExit(main())
    except AssertionError as error:
        print(f"FAIL runtime CLI: {error}", file=sys.stderr)
        raise SystemExit(1)
