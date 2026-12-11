#!/usr/bin/env python3
from __future__ import annotations

from http import client as http_client
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
from contextlib import contextmanager
from pathlib import Path
from typing import Any, Iterator

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release/prompt-contract"
FIXTURE = ROOT / "scripts/provider_fixture.py"


def require(condition: bool, message: str) -> None:
    if not condition: raise AssertionError(message)


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


@contextmanager
def server(mode: str = "auto", provider: Path | None = None) -> Iterator[int]:
    port = free_port()
    with tempfile.TemporaryDirectory(prefix="prompt-contract-library-") as library:
        environment = os.environ.copy()
        environment["PROMPT_CONTRACT_FIXTURE_MODE"] = mode
        environment["PROMPT_CONTRACT_LIBRARY_HOME"] = library
        process = subprocess.Popen(
            [str(BINARY), "ui", "--bind", f"127.0.0.1:{port}", "--no-open",
             "--provider", str(provider or FIXTURE)],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, env=environment,
        )
        try:
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise AssertionError(f"UI exited early: {process.stderr.read()}")
                try:
                    status, _, _ = http(port, "GET", "/health")
                    if status == 200: break
                except OSError:
                    time.sleep(0.05)
            else:
                raise AssertionError("UI did not become ready")
            yield port
        finally:
            process.terminate()
            try: process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill(); process.wait(timeout=5)


def http(port: int, method: str, path: str, body: bytes = b"", headers: dict[str, str] | None = None) -> tuple[int, dict[str, str], bytes]:
    connection = http_client.HTTPConnection("127.0.0.1", port, timeout=15)
    request_headers = dict(headers or {})
    if body and "Content-Type" not in request_headers:
        request_headers["Content-Type"] = "application/json"
    connection.request(method, path, body=body, headers=request_headers)
    response = connection.getresponse()
    data = response.read()
    normalized = {key.lower(): value for key, value in response.getheaders()}
    connection.close()
    return response.status, normalized, data


def post_json(port: int, path: str, value: Any) -> tuple[int, dict[str, str], dict[str, Any]]:
    status, headers, body = http(port, "POST", path, json.dumps(value, ensure_ascii=False).encode())
    return status, headers, json.loads(body)


def main() -> int:
    request = json.loads((ROOT / "examples/provider-request.json").read_text(encoding="utf-8"))
    example = json.loads((ROOT / "examples/queue-repair.json").read_text(encoding="utf-8"))
    with server() as port:
        status, headers, body = http(port, "GET", "/")
        require(status == 200 and "프롬프트".encode() in body, "UI root failed")
        require("default-src 'self'" in headers.get("content-security-policy", ""), "CSP missing")
        require(headers.get("x-content-type-options") == "nosniff", "nosniff missing")

        status, _, health = http(port, "GET", "/health")
        require(status == 200 and json.loads(health).get("provider") == "configured", "health failed")

        status, _, stages = http(port, "GET", "/api/stages")
        stage_body = json.loads(stages)
        require(status == 200 and stage_body["schemaVersion"] == 2 and len(stage_body["stages"]) == 8, "stage catalog failed")
        status, _, stage_context = http(port, "GET", "/api/stages/build/context")
        stage_context_body = json.loads(stage_context)
        require(status == 200 and "prompt-contract-stage-context" in stage_context_body.get("context", ""), "stage context failed")
        request["settings"]["extraContext"] = stage_context_body["context"]

        status, _, _ = http(port, "GET", "/api/stages/G5/context")
        require(status == 404, "retired stage endpoint remains active")
        _, _, release = http(port, "GET", "/api/stages/release/context")
        denied_settings = {**request["settings"], "extraContext": json.loads(release)["context"]}
        status, _, denied = post_json(port, "/api/draft", {**request, "settings": denied_settings})
        require(
            status == 400 and "external_side_effect" in denied.get("error", {}).get("message", ""),
            "release without structured approval reached the provider",
        )

        status, _, question = post_json(port, "/api/draft", request)
        require(status == 200 and question.get("status") == "question", "draft question failed")
        request["conversation"].extend([
            {"role": "assistant", "content": question["question"]},
            {"role": "user", "content": question["suggestedAnswers"][0]},
        ])
        status, _, compiled = post_json(port, "/api/draft", request)
        require(status == 200 and compiled.get("status") == "compiled", "draft contract failed")
        require(compiled.get("prompt", "").startswith("# "), "canonical compiled prompt missing")
        require(compiled.get("library", {}).get("id"), "compiled prompt was not auto-saved")
        require(compiled.get("library", {}).get("stageId") == "build", "saved stage identity missing")
        status, _, saved = http(port, "GET", "/api/prompts?query=queue&stage=build")
        saved_body = json.loads(saved)
        require(status == 200 and saved_body.get("count") == 1, "saved prompt search failed")
        require(saved_body["prompts"][0]["prompt"] == compiled["prompt"], "saved prompt content drifted")
        status, _, duplicate = post_json(port, "/api/draft", request)
        require(status == 200 and duplicate.get("library", {}).get("useCount") == 2, "prompt deduplication failed")

        status, _, outcome = post_json(port, "/api/compile", example)
        require(status == 200 and outcome.get("status") == "valid", "compile API failed")
        status, _, _ = http(port, "POST", "/api/draft", b"{}", {"Content-Type": "text/plain"})
        require(status == 415, "draft content type boundary failed")
        status, _, _ = http(port, "POST", "/api/draft", b" " * (128 * 1024 + 1), {"Content-Type": "application/json"})
        require(status == 413, "provider HTTP size boundary failed")

    with tempfile.TemporaryDirectory() as directory:
        slow = Path(directory) / "slow_provider.py"
        slow.write_text(
            "#!/usr/bin/env python3\n"
            "import sys, time\n"
            "sys.stdin.buffer.read()\n"
            "time.sleep(4)\n"
            "sys.exit(1)\n",
            encoding="utf-8",
        )
        slow.chmod(0o755)
        with server(provider=slow) as port:
            draft = threading.Thread(
                target=lambda: http(port, "POST", "/api/draft", json.dumps(request).encode()),
                daemon=True,
            )
            draft.start()
            time.sleep(0.7)
            started = time.monotonic()
            status, _, _ = http(port, "GET", "/health")
            elapsed = time.monotonic() - started
            require(status == 200, "health failed while a provider turn was in flight")
            require(elapsed < 2, f"UI was blocked by an in-flight provider turn for {elapsed:.1f}s")
            draft.join(timeout=20)

    with server("error") as port:
        status, _, failure = post_json(port, "/api/draft", json.loads((ROOT / "examples/provider-request.json").read_text(encoding="utf-8")))
        require(status == 503, f"retryable provider failure status was {status}")
        require(failure.get("error", {}).get("code") == "FIXTURE_PROVIDER_FAILURE", "provider HTTP error identity missing")

    print("PASS runtime: loopback UI assets/security, stage context and release boundary, provider question → compiled contract")
    print("PASS runtime: compiled prompts are auto-saved, searchable, stage-filtered, and deduplicated")
    print("PASS runtime: content-type, size, and retryable provider failure boundaries")
    print("PASS runtime: an in-flight provider turn does not block other UI connections")
    return 0


if __name__ == "__main__":
    try: raise SystemExit(main())
    except AssertionError as error:
        print(f"FAIL runtime UI: {error}", file=sys.stderr)
        raise SystemExit(1)
