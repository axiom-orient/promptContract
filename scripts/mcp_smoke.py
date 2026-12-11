#!/usr/bin/env python3
from __future__ import annotations

import json
import os
import select
import subprocess
import sys
import tempfile
import time
import tomllib
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release/prompt-contract"
FIXTURE = ROOT / "scripts/provider_fixture.py"
PROTOCOL = "2025-11-25"
EXPECTED_VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]


def request(identifier: int | str, method: str, params: dict[str, Any]) -> dict[str, Any]:
    return {"jsonrpc": "2.0", "id": identifier, "method": method, "params": params}


def require(condition: bool, message: str) -> None:
    if not condition: raise AssertionError(message)


def run(frames: list[dict[str, Any]], env: dict[str, str] | None = None) -> list[dict[str, Any]]:
    environment = os.environ.copy()
    if env: environment.update(env)
    payload = "".join(json.dumps(frame, ensure_ascii=False, separators=(",", ":")) + "\n" for frame in frames)
    completed = subprocess.run(
        [str(BINARY), "mcp", "--provider", str(FIXTURE)], input=payload, text=True,
        capture_output=True, check=False, timeout=30, env=environment,
    )
    require(completed.returncode == 0, f"MCP process failed: {completed.stderr}")
    require(not completed.stderr, f"MCP wrote stderr: {completed.stderr}")
    return [json.loads(line) for line in completed.stdout.splitlines() if line.strip()]


def result(response: dict[str, Any]) -> dict[str, Any]:
    value = response.get("result")
    require(isinstance(value, dict), f"missing MCP result: {response}")
    return value


def main() -> int:
    provider_request = json.loads((ROOT / "examples/provider-request.json").read_text(encoding="utf-8"))
    example = json.loads((ROOT / "examples/queue-repair.json").read_text(encoding="utf-8"))
    frames = [
        request("initialize", "initialize", {
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": {"name": "smoke", "version": "1.0.0"},
            "_meta": {"traceId": "init-1"},
        }),
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        request("tools", "tools/list", {"_meta": {"traceId": "list-1"}}),
        request("question", "tools/call", {"name": "draft_development_contract", "arguments": provider_request}),
        request("compile", "tools/call", {"name": "compile_development_contract", "arguments": example}),
        request("validate", "tools/call", {"name": "validate_development_contract", "arguments": example}),
        request("models", "tools/call", {"name": "list_mental_models", "arguments": {}}),
        request("unknown", "tools/call", {"name": "unknown", "arguments": {}}),
        request("simple", "tools/call", {"name": "draft_development_contract", "arguments": {"request": "Fix duplicate queue execution"}}),
        request("blank", "tools/call", {"name": "draft_development_contract", "arguments": {"request": " \n\t"}}),
        request("too-many-chars", "tools/call", {"name": "draft_development_contract", "arguments": {"request": "한" * 2049}}),
        request("max-multibyte", "tools/call", {"name": "draft_development_contract", "arguments": {"request": "😀" * 2048}}),
    ]
    responses = run(frames)
    require(len(responses) == len(frames) - 1, "MCP response count mismatch")
    by_id = {response.get("id"): response for response in responses}
    initialization = result(by_id["initialize"])
    require(initialization.get("protocolVersion") == PROTOCOL, "MCP initialization negotiation drifted")
    require(initialization.get("serverInfo", {}).get("version") == EXPECTED_VERSION, "MCP package version drifted")
    require(initialization.get("capabilities", {}).get("tools") is not None, "MCP tools capability missing")
    tools = result(by_id["tools"]).get("tools")
    require(isinstance(tools, list) and [tool.get("name") for tool in tools] == [
        "draft_development_contract", "compile_development_contract",
        "validate_development_contract", "list_mental_models",
    ], "MCP tool surface drifted")
    draft_schema = tools[0].get("inputSchema", {})
    require(
        isinstance(draft_schema.get("oneOf"), list)
        and draft_schema["oneOf"][0].get("required") == ["request"],
        "MCP draft simple input shape is not advertised",
    )
    simple_request_schema = draft_schema["oneOf"][0]["properties"]["request"]
    require(
        simple_request_schema.get("maxLength") == 2048
        and isinstance(simple_request_schema.get("pattern"), str),
        "MCP draft simple input limits are not advertised",
    )
    question = result(by_id["question"])
    require(question.get("isError") is False, "draft tool returned error")
    require(question.get("structuredContent", {}).get("status") == "question", "draft question missing")
    require(result(by_id["compile"]).get("structuredContent", {}).get("status") == "valid", "compile tool failed")
    require(result(by_id["validate"]).get("structuredContent", {}).get("status") == "valid", "validate tool failed")
    model_schema = json.loads((ROOT / "schemas/contract.schema.json").read_text(encoding="utf-8"))["properties"]["mental_models"]
    catalog = result(by_id["models"])["structuredContent"]
    require(
        [model["id"] for model in catalog["models"]] == model_schema["items"]["properties"]["id"]["enum"]
        and catalog["maximum_selected"] == model_schema["maxItems"],
        "MCP mental-model registry differs from the contract schema",
    )
    require(by_id["unknown"].get("error", {}).get("code") == -32602, "unknown tool must be invalid params")
    simple = result(by_id["simple"])
    require(simple.get("isError") is False, "simple draft tool returned error")
    require(simple.get("structuredContent", {}).get("status") == "question", "simple draft question missing")
    for identifier, label in [("blank", "blank"), ("too-many-chars", "too-many-chars")]:
        invalid_simple = result(by_id[identifier])
        require(invalid_simple.get("isError") is True, f"{label} simple request was accepted")
        require(
            invalid_simple.get("structuredContent", {}).get("error", {}).get("code")
            == "PROVIDER_REQUEST_INVALID",
            f"{label} simple request lost its error identity",
        )
    max_multibyte = result(by_id["max-multibyte"])
    require(max_multibyte.get("isError") is False, "bounded multibyte request was rejected")

    failure = run(
        [
            request("initialize", "initialize", {
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "smoke", "version": "1.0.0"},
            }),
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            request("failure", "tools/call", {"name": "draft_development_contract", "arguments": provider_request}),
        ],
        {"PROMPT_CONTRACT_FIXTURE_MODE": "error"},
    )[1]
    failure_result = result(failure)
    require(failure_result.get("isError") is True, "provider failure must be an MCP tool error")
    require(failure_result.get("structuredContent", {}).get("error", {}).get("code") == "FIXTURE_PROVIDER_FAILURE", "MCP provider error identity missing")

    preinitialize = run([
        {"jsonrpc": "2.0", "method": "notifications/initialized", "params": {"_meta": "invalid"}},
        request("before-init", "tools/list", {}),
    ])
    require(len(preinitialize) == 1, "pre-initialize notification must remain a notification")
    require(preinitialize[0].get("error", {}).get("code") == -32600, "pre-initialize notification unlocked the session")

    with tempfile.TemporaryDirectory() as directory:
        slow_provider = Path(directory) / "slow_provider.py"
        slow_provider.write_text(
            "#!/usr/bin/env python3\n"
            "import json, os, sys, time\n"
            "from pathlib import Path\n"
            "request = json.load(sys.stdin)\n"
            "directory = Path(__file__).parent\n"
            "(directory / f'ready-{os.getpid()}').touch()\n"
            "deadline = time.monotonic() + 20\n"
            "while not (directory / 'release').exists():\n"
            "    if time.monotonic() >= deadline: raise TimeoutError('provider release missing')\n"
            "    time.sleep(.02)\n"
            "json.dump({'status':'ok','schemaVersion':1,'requestId':request['requestId'],"
            "'provider':{'adapter':'slow-fixture','model':'slow','attempts':1},"
            "'result':{'type':'question','question':'완료 기준은?','reason':'success'}}, sys.stdout)\n"
            "sys.stdout.write('\\n')\n",
            encoding="utf-8",
        )
        slow_provider.chmod(0o755)
        process = subprocess.Popen(
            [str(BINARY), "mcp", "--provider", str(slow_provider)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )
        pending = b""

        def read_response(deadline: float) -> dict[str, Any] | None:
            nonlocal pending
            # Keep readiness checks and reads on the same pipe buffer.
            while b"\n" not in pending:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not select.select([process.stdout], [], [], remaining)[0]:
                    return None
                chunk = os.read(process.stdout.fileno(), 8192)
                if not chunk:
                    return None
                pending += chunk
            frame, _, pending = pending.partition(b"\n")
            return json.loads(frame)

        try:
            initialize_frame = request("init", "initialize", {
                "protocolVersion": PROTOCOL,
                "capabilities": {},
                "clientInfo": {"name": "smoke", "version": "1.0.0"},
            })
            process.stdin.write(json.dumps(initialize_frame) + "\n")
            process.stdin.flush()
            initialized = read_response(time.monotonic() + 2)
            require(initialized is not None and initialized.get("id") == "init", "MCP initialize response missing")
            process.stdin.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/initialized"}) + "\n")
            for index in range(9):
                process.stdin.write(json.dumps(request(f"draft-{index}", "tools/call", {"name": "draft_development_contract", "arguments": provider_request})) + "\n")
            process.stdin.flush()
            started = time.monotonic()
            process.stdin.write(json.dumps(request("ping", "ping", {})) + "\n")
            process.stdin.flush()
            responses = []
            while (response := read_response(started + 5.0)) is not None:
                responses.append(response)
                if response.get("id") == "ping":
                    break
            require(any(response.get("id") == "ping" for response in responses), "MCP ping was not answered while provider was in flight")
            release = Path(directory) / "release"
            ready_deadline = time.monotonic() + 5
            ready = list(Path(directory).glob("ready-*"))
            while len(ready) < 8 and time.monotonic() < ready_deadline:
                time.sleep(0.02)
                ready = list(Path(directory).glob("ready-*"))
            require(
                len(ready) == 8,
                f"only {len(ready)}/8 providers received EOF before releasing their peers",
            )
            release.touch()
            deadline = time.monotonic() + 12
            while len(responses) < 10 and (response := read_response(deadline)) is not None:
                responses.append(response)
            by_id = {response.get("id"): response for response in responses}
            require(
                len(responses) == 10 and set(by_id) == {"ping", *(f"draft-{index}" for index in range(9))},
                f"MCP responses were incomplete: {sorted(by_id, key=str)}",
            )
            require(by_id["draft-8"].get("error", {}).get("code") == -32001, "MCP provider worker cap was not enforced")
            for index in range(8):
                provider_result = result(by_id[f"draft-{index}"])
                require(
                    provider_result.get("isError") is False
                    and provider_result.get("structuredContent", {}).get("status") == "question",
                    f"draft-{index} did not return its provider result",
                )
        finally:
            (Path(directory) / "release").touch()
            process.stdin.close()
            process.wait(timeout=15)
            require(not process.stderr.read(), "MCP slow-provider wrote stderr")

    print("PASS runtime: MCP initialize/initialized lifecycle, ping liveness, reserved metadata, fixed four-tool surface, provider draft, compile, validate, models")
    print("PASS runtime: unknown tool and provider failure remain explicit")
    return 0


if __name__ == "__main__":
    try: raise SystemExit(main())
    except AssertionError as error:
        print(f"FAIL runtime MCP: {error}", file=sys.stderr)
        raise SystemExit(1)
