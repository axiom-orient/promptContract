#!/usr/bin/env python3
from __future__ import annotations

import hashlib
import json
import re
import stat
import subprocess
import sys
import tomllib
from collections import Counter
from html.parser import HTMLParser
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
EXCLUDED_PARTS = {".git", ".gjc", "target", "dist", "node_modules", "__pycache__", ".pytest_cache", "__MACOSX"}
DELIVERY_FILES = {"FILE-MANIFEST.json", "SHA256SUMS.txt"}
EXPECTED_CONTRACT_FIELDS = {
    "language", "task", "classification", "mental_models", "input_artifacts",
    "repository_context", "source_of_truth", "scope", "non_scope", "authority",
    "requirements", "constraints", "architecture_boundaries", "deliverables",
    "acceptance_criteria", "work_items", "failure_scenarios", "verification",
    "candidate_identity", "unknowns", "response_requirements",
}


def fail(message: str) -> None:
    raise AssertionError(message)


def load_json(path: str) -> Any:
    return json.loads((ROOT / path).read_text(encoding="utf-8"))


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def normalized_mode(path: Path) -> str:
    return f"{(0o755 if path.stat().st_mode & stat.S_IXUSR else 0o644):04o}"


def payload_files() -> dict[str, Path]:
    return {
        path.relative_to(ROOT).as_posix(): path
        for path in ROOT.rglob("*")
        if path.is_file()
        and path.name not in DELIVERY_FILES
        and not any(part in EXCLUDED_PARTS for part in path.relative_to(ROOT).parts)
        and path.suffix not in {".pyc", ".zip"}
        and path.name != ".DS_Store"
    }


def _verify_delivery_metadata(revision: str) -> bool:
    manifest_path = ROOT / "FILE-MANIFEST.json"
    sums_path = ROOT / "SHA256SUMS.txt"
    present = (manifest_path.exists(), sums_path.exists())
    if present == (False, False):
        fail("FILE-MANIFEST.json and SHA256SUMS.txt are required")
    if present != (True, True):
        fail("FILE-MANIFEST.json and SHA256SUMS.txt must appear together")
    manifest = load_json("FILE-MANIFEST.json")
    if manifest.get("format") != "prompt-contract-file-manifest/1":
        fail("unexpected delivery manifest format")
    if manifest.get("revision") != revision:
        fail("delivery manifest revision does not match REVISION")
    records = manifest.get("files")
    if not isinstance(records, list) or manifest.get("payload_files") != len(records):
        fail("delivery manifest file count is invalid")
    expected: dict[str, dict[str, Any]] = {}
    for record in records:
        if not isinstance(record, dict):
            fail("delivery manifest record must be an object")
        rel = record.get("path")
        if not isinstance(rel, str) or not rel or rel in expected:
            fail(f"invalid or duplicate manifest path: {rel!r}")
        path = Path(rel)
        if path.is_absolute() or ".." in path.parts or path.name in DELIVERY_FILES:
            fail(f"unsafe manifest path: {rel}")
        expected[rel] = record
    actual = payload_files()
    if set(actual) != set(expected):
        fail(
            "delivery payload inventory mismatch: "
            f"missing={sorted(set(expected)-set(actual))[:5]} "
            f"extra={sorted(set(actual)-set(expected))[:5]}"
        )
    for rel, record in expected.items():
        data = actual[rel].read_bytes()
        if record.get("bytes") != len(data) or record.get("sha256") != sha256_bytes(data):
            fail(f"delivery payload content mismatch: {rel}")
        if record.get("mode") != normalized_mode(actual[rel]):
            fail(f"delivery payload mode mismatch: {rel}")
    sums: dict[str, str] = {}
    for line in sums_path.read_text(encoding="utf-8").splitlines():
        if "  " not in line:
            fail("SHA256SUMS.txt contains a malformed line")
        digest, rel = line.split("  ", 1)
        if rel in sums:
            fail(f"SHA256SUMS.txt duplicate: {rel}")
        sums[rel] = digest
    if sums != {rel: record["sha256"] for rel, record in expected.items()}:
        fail("SHA256SUMS.txt does not match FILE-MANIFEST.json")
    return True


def verify_delivery_metadata(revision: str) -> bool:
    return _verify_delivery_metadata(revision)


def resolve_ref(ref: str, root_schema: dict[str, Any]) -> dict[str, Any]:
    if not ref.startswith("#/"):
        fail(f"unsupported non-local schema reference: {ref}")
    value: Any = root_schema
    for part in ref[2:].split("/"):
        part = part.replace("~1", "/").replace("~0", "~")
        if not isinstance(value, dict) or part not in value:
            fail(f"unresolved schema reference: {ref}")
        value = value[part]
    if not isinstance(value, dict):
        fail(f"schema reference does not target an object: {ref}")
    return value


def type_matches(value: Any, kind: str) -> bool:
    return {
        "object": isinstance(value, dict),
        "array": isinstance(value, list),
        "string": isinstance(value, str),
        "boolean": isinstance(value, bool),
        "null": value is None,
        "integer": isinstance(value, int) and not isinstance(value, bool),
        "number": isinstance(value, (int, float)) and not isinstance(value, bool),
    }.get(kind, False)


def validate_schema(value: Any, schema: dict[str, Any], root: dict[str, Any] | None = None, path: str = "$") -> None:
    root = root or schema
    if "$ref" in schema:
        validate_schema(value, resolve_ref(schema["$ref"], root), root, path)
        return
    for keyword, exact in (("const", schema.get("const")),):
        if keyword in schema and value != exact:
            fail(f"{path}: expected const {exact!r}, got {value!r}")
    if "enum" in schema and value not in schema["enum"]:
        fail(f"{path}: {value!r} not in enum")
    if "if" in schema:
        try:
            validate_schema(value, schema["if"], root, path)
        except AssertionError:
            branch = schema.get("else")
        else:
            branch = schema.get("then")
        if branch is not None:
            validate_schema(value, branch, root, path)
    for keyword in ("oneOf", "anyOf"):
        if keyword in schema:
            successes = 0
            failures: list[str] = []
            for branch in schema[keyword]:
                try:
                    validate_schema(value, branch, root, path)
                    successes += 1
                except AssertionError as error:
                    failures.append(str(error))
            if successes == 0 or (keyword == "oneOf" and successes != 1):
                fail(f"{path}: {keyword} matched {successes} branches; {'; '.join(failures[:3])}")
            return
    kinds = schema.get("type")
    if isinstance(kinds, str):
        kinds = [kinds]
    if isinstance(kinds, list) and not any(type_matches(value, kind) for kind in kinds):
        fail(f"{path}: expected type {kinds!r}, got {type(value).__name__}")
    if isinstance(value, dict):
        properties = schema.get("properties", {})
        missing = set(schema.get("required", [])) - value.keys()
        if missing:
            fail(f"{path}: missing required keys {sorted(missing)!r}")
        if schema.get("additionalProperties") is False:
            unknown = value.keys() - properties.keys()
            if unknown:
                fail(f"{path}: unknown keys {sorted(unknown)!r}")
        for key, child in value.items():
            child_schema = properties.get(key)
            if isinstance(child_schema, dict):
                validate_schema(child, child_schema, root, f"{path}.{key}")
    if isinstance(value, list):
        if "minItems" in schema and len(value) < schema["minItems"]:
            fail(f"{path}: too few items")
        if "maxItems" in schema and len(value) > schema["maxItems"]:
            fail(f"{path}: too many items")
        if schema.get("uniqueItems") and len({json.dumps(item, sort_keys=True) for item in value}) != len(value):
            fail(f"{path}: duplicate array items")
        item_schema = schema.get("items")
        if isinstance(item_schema, dict):
            for index, child in enumerate(value):
                validate_schema(child, item_schema, root, f"{path}[{index}]")
    if isinstance(value, str):
        if "minLength" in schema and len(value) < schema["minLength"]:
            fail(f"{path}: string shorter than minLength")
        if "maxLength" in schema and len(value) > schema["maxLength"]:
            fail(f"{path}: string longer than maxLength")
        if "pattern" in schema and re.search(schema["pattern"], value) is None:
            fail(f"{path}: string does not match pattern")
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        if "minimum" in schema and value < schema["minimum"]:
            fail(f"{path}: number below minimum")
        if "maximum" in schema and value > schema["maximum"]:
            fail(f"{path}: number above maximum")


class HtmlInventory(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.ids: list[str] = []
        self.assets: list[str] = []
        self.elements: dict[str, tuple[str, dict[str, str | None]]] = {}

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        values = dict(attrs)
        element_id = values.get("id")
        if element_id:
            self.ids.append(element_id)
            self.elements[element_id] = (tag, values)
        if tag == "script" and values.get("src"):
            self.assets.append(values["src"] or "")
        if tag == "link" and values.get("href"):
            self.assets.append(values["href"] or "")


def scan_rust_delimiters(path: Path) -> None:
    text = path.read_text(encoding="utf-8")
    stack: list[tuple[str, int]] = []
    pairs = {"(": ")", "[": "]", "{": "}"}
    closers = set(pairs.values())
    i = 0
    line = 1
    state = "normal"
    block_depth = 0
    raw_hashes = 0
    while i < len(text):
        char = text[i]
        nxt = text[i + 1] if i + 1 < len(text) else ""
        if char == "\n":
            line += 1
        if state == "line_comment":
            if char == "\n": state = "normal"
            i += 1; continue
        if state == "block_comment":
            if char == "/" and nxt == "*": block_depth += 1; i += 2; continue
            if char == "*" and nxt == "/":
                block_depth -= 1; i += 2
                if block_depth == 0: state = "normal"
                continue
            i += 1; continue
        if state == "string":
            if char == "\\": i += 2; continue
            if char == '"': state = "normal"
            i += 1; continue
        if state == "char":
            if char == "\\": i += 2; continue
            if char == "'": state = "normal"
            i += 1; continue
        if state == "raw":
            if char == '"' and text.startswith("#" * raw_hashes, i + 1):
                i += raw_hashes + 1; state = "normal"; continue
            i += 1; continue
        if char == "/" and nxt == "/": state = "line_comment"; i += 2; continue
        if char == "/" and nxt == "*": state = "block_comment"; block_depth = 1; i += 2; continue
        raw_match = re.match(r'(?:br|r)(#+)?"', text[i:])
        if raw_match:
            raw_hashes = len(raw_match.group(1) or ""); state = "raw"; i += raw_match.end(); continue
        if char == '"' or (char == "b" and nxt == '"'):
            state = "string"; i += 2 if char == "b" else 1; continue
        if char == "'":
            end = i + (3 if i + 1 < len(text) and text[i + 1] == "\\" else 2)
            if end < len(text) and text[end] == "'": state = "char"; i += 1; continue
        if char in pairs:
            stack.append((char, line))
        elif char in closers:
            if not stack: fail(f"{path.relative_to(ROOT)}:{line}: unmatched {char}")
            opener, opener_line = stack.pop()
            if pairs[opener] != char:
                fail(f"{path.relative_to(ROOT)}:{line}: {char} closes {opener} from {opener_line}")
        i += 1
    if state in {"string", "raw", "block_comment", "char"}:
        fail(f"{path.relative_to(ROOT)}: unterminated lexical state {state}")
    if stack:
        opener, opener_line = stack[-1]
        fail(f"{path.relative_to(ROOT)}:{opener_line}: unclosed {opener}")


def verify_package_identity() -> tuple[str, bool]:
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    package = cargo["package"]
    version = package.get("version")
    if package.get("name") != "prompt-contract":
        fail("Cargo package name must be prompt-contract")
    if not isinstance(version, str) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        fail("Cargo package version must use major.minor.patch")
    readme_title = (ROOT / "README.md").read_text(encoding="utf-8").partition("\n")[0]
    if readme_title != f"# promptContract {version}":
        fail("README title must match the Cargo package version")
    if package.get("rust-version") != "1.97.1":
        fail("Rust toolchain contract drifted")
    dependency = cargo.get("dependencies", {}).get("vergerail")
    if dependency != {"path": "vendor/vergerail"}:
        fail("Vergerail must be one explicit path adapter dependency")
    rustix = cargo.get("dependencies", {}).get("rustix")
    if rustix != {"version": "1.1.4", "features": ["process"]}:
        fail("the provider session supervisor must use the pinned safe process API")
    bins = {entry["name"]: entry["path"] for entry in cargo.get("bin", [])}
    if bins != {
        "prompt-contract": "src/main.rs",
        "prompt-contract-provider-session": "src/bin/prompt-contract-provider-session.rs",
        "prompt-contract-vergerail": "src/bin/prompt-contract-vergerail.rs",
    }:
        fail("binary surface drifted")
    revision = (ROOT / "REVISION").read_text(encoding="utf-8").strip()
    if not re.fullmatch(rf"prompt-contract-{re.escape(version)}-[0-9]{{8}}\.[0-9]+", revision):
        fail("REVISION must use the Cargo package version and a dated revision")
    vendor = tomllib.loads((ROOT / "vendor/vergerail/Cargo.toml").read_text(encoding="utf-8"))
    if vendor["package"].get("name") != "vergerail" or vendor["package"].get("version") != "0.3.0":
        fail("vendored Vergerail identity drifted")
    if vendor["package"].get("autobins") is not False:
        fail("vendored provider must not expose unrelated binaries")
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    root_packages = [entry for entry in lock["package"] if entry["name"] == "prompt-contract"]
    if len(root_packages) != 1 or root_packages[0]["version"] != version:
        fail("Cargo.lock must identify the current Cargo package version")
    if "vergerail" not in root_packages[0].get("dependencies", []):
        fail("Cargo.lock does not pin the root/provider dependency graph")
    return revision, verify_delivery_metadata(revision)


def verify_schemas() -> None:
    contract_schema = load_json("schemas/contract.schema.json")
    example = load_json("examples/queue-repair.json")
    validate_schema(example, contract_schema)
    if set(contract_schema.get("required", [])) != EXPECTED_CONTRACT_FIELDS:
        fail("canonical contract fields drifted")
    identity_cases = {
        "planner": "local_write",
        "executor": "local_write",
        "judge": "read_only",
    }
    for control, level in identity_cases.items():
        candidate = {
            **example,
            "classification": {**example["classification"], "control": control},
            "authority": {**example["authority"], "maximum_level": level},
        }
        validate_schema(candidate, contract_schema)
        candidate["candidate_identity"] = []
        if control == "planner":
            validate_schema(candidate, contract_schema)
            continue
        try:
            validate_schema(candidate, contract_schema)
        except AssertionError as error:
            if not str(error).startswith("$.candidate_identity:"):
                raise
        else:
            fail(f"{control} contract schema must require a candidate identity")
    models = contract_schema["properties"]["mental_models"]
    if models.get("minItems") != 0 or models.get("maxItems") != 5:
        fail("mental-model contract must remain optional 0..5")
    model_properties = models.get("items", {}).get("properties", {})
    decision = model_properties.get("decision")
    if "decision" not in models.get("items", {}).get("required", []):
        fail("mental-model decision must be required")
    if not isinstance(decision, dict) or decision.get("maxLength") != 600 or decision.get("minLength") != 1:
        fail("mental-model decision must be a bounded nonblank string")

    request_schema = load_json("schemas/provider-request.schema.json")
    request = load_json("examples/provider-request.json")
    validate_schema(request, request_schema)

    envelope_schema = load_json("schemas/provider-envelope.schema.json")
    envelope_attempts = envelope_schema["$defs"]["provider"]["properties"]["attempts"]
    if envelope_attempts.get("minimum") != 1 or envelope_attempts.get("maximum") != 3:
        fail("provider envelope attempts must remain bounded to 1..=3")
    question = {
        "status": "ok", "schemaVersion": 1, "requestId": request["requestId"],
        "provider": {"adapter": "fixture", "model": "fixture", "attempts": 3},
        "result": {"type": "question", "question": "완료 기준은?", "reason": "success", "suggestedAnswers": ["테스트 통과"]},
    }
    validate_schema(question, envelope_schema)
    question["provider"]["attempts"] = 4
    try:
        validate_schema(question, envelope_schema)
    except AssertionError:
        pass
    else:
        fail("provider envelope schema must reject attempt four")
    question["provider"]["attempts"] = 3
    error = {
        "status": "error", "schemaVersion": 1, "requestId": request["requestId"],
        "error": {"code": "X", "message": "failed", "retryable": False},
    }
    validate_schema(error, envelope_schema)

    draft_schema = load_json("schemas/draft-response.schema.json")
    draft_attempts = [
        branch["properties"]["provider"]["properties"]["attempts"]
        for branch in draft_schema["oneOf"]
        if "provider" in branch.get("properties", {})
    ]
    if len(draft_attempts) != 2 or any(
        item.get("minimum") != 1 or item.get("maximum") != 3
        for item in draft_attempts
    ):
        fail("draft response attempts must remain bounded to 1..=3")
    validate_schema({
        "status": "question", "provider": question["provider"], "question": "완료 기준은?",
        "reason": "success", "suggestedAnswers": ["테스트 통과"],
    }, draft_schema)
    validate_schema({
        "status": "compiled", "provider": question["provider"], "contract": example,
        "prompt": "# Contract\n",
        "rendering": {'target': {'type': 'frontier'}, 'model': 'gpt-6-astra', 'resolvedCase': 'implementation', 'profileId': 'frontier-20260905.1', 'strategy': 'frontier_autonomy', 'researchedAsOf': '2026-09-05', 'sourceIds': ['OA-ASTRA-GUIDE'], 'qualification': 'NOT_LIVE_EVALUATED'},
    }, draft_schema)
    draft_attempt_four = {
        "status": "compiled",
        "provider": {**question["provider"], "attempts": 4},
        "contract": example,
        "prompt": "# Contract\n",
        "rendering": {'target': {'type': 'frontier'}, 'model': 'gpt-6-astra', 'resolvedCase': 'implementation', 'profileId': 'frontier-20260905.1', 'strategy': 'frontier_autonomy', 'researchedAsOf': '2026-09-05', 'sourceIds': ['OA-ASTRA-GUIDE'], 'qualification': 'NOT_LIVE_EVALUATED'},
    }
    try:
        validate_schema(draft_attempt_four, draft_schema)
    except AssertionError:
        pass
    else:
        fail("draft response schema must reject attempt four")

    outcome_schema = load_json("schemas/outcome.schema.json")
    validate_schema({"status": "valid", "prompt": "# Prompt", "diagnostics": [], "metadata": {}}, outcome_schema)

    experiment_schema = load_json("schemas/prompt-experiment.schema.json")
    validate_schema(load_json("examples/quality/prompt-experiment.json"), experiment_schema)
    fragment_schema = load_json("schemas/prompt-fragment-corpus.schema.json")
    validate_schema(load_json("examples/quality/prompt-fragments.json"), fragment_schema)
    library_schema = load_json("schemas/prompt-library.schema.json")
    validate_schema({"schemaVersion": 1, "prompts": []}, library_schema)


def verify_product_boundaries() -> None:
    required_files = {
        "src/lib.rs", "src/draft.rs", "src/provider.rs", "src/provider_protocol.rs",
        "src/stage_program.rs", "prompts/stage-program.json", "schemas/stage-program.schema.json",
        "src/bin/prompt-contract-provider-session.rs", "tests/provider_session.rs",
        "src/bin/prompt-contract-vergerail.rs", "schemas/provider-request.schema.json",
        "schemas/provider-envelope.schema.json", "schemas/draft-response.schema.json",
        "scripts/provider_fixture.py", "scripts/provider_smoke.py", "scripts/prompt_quality_eval.py",
        "scripts/prompt_quality_eval_test.py",
        "src/experiment.rs",
        "src/library.rs", "schemas/prompt-library.schema.json",
        "scripts/verify_stage_program.py", "docs/PROMPT_PROGRAM.md",
        "scripts/verify_live_stage_receipts.py", "docs/PROMPT_PROGRAM_EVAL.md",
        "evidence/live-stage-g0-20260815.json",
        "evidence/live-stage-g8-denied-20260815.json",
        "examples/repository-analysis-request.json", "docs/PROVIDER.md", "NOTICE.md",
        "examples/quality/repository-completion.json", "examples/quality/implementation.json",
        "examples/quality/review.json",
        "examples/quality/prompt-experiment.json", "schemas/prompt-experiment.schema.json",
        "examples/quality/prompt-fragments.json", "schemas/prompt-fragment-corpus.schema.json",
    }
    missing = sorted(path for path in required_files if not (ROOT / path).is_file())
    if missing:
        fail(f"provider product boundary is incomplete: {missing}")

    source = "\n".join(path.read_text(encoding="utf-8") for path in (ROOT / "src").rglob("*.rs"))
    for required in [
        "trait ContractProvider", "struct CommandProvider", "PROMPT_CONTRACT_PROVIDER",
        "prompt-contract-vergerail", "draft_development_contract", '"/api/draft"',
        "validate_and_compile_contract_value", "PROVIDER_TIMEOUT", "TEXT_ONLY_BOUNDARY_VIOLATED",
        "rustix::process::setsid", "owned_session_members", "from_simple_request",
        "Command::Ask", "Command::Stages", "Command::Stage", "simple_request_schema",
        "MAX_EXTRA_CONTEXT_CHARS", "stage_for_request(self)?",
        "settings.extra_context", "stage_program", "PromptStore", "/api/stages", "/api/prompts",
    ]:
        if required not in source:
            fail(f"required provider/core boundary missing: {required}")
    for forbidden in ["ProviderRegistry", "PluginRegistry", "dyn Any", "FallbackProvider", "ProviderChain"]:
        if forbidden in source:
            fail(f"unnecessary or misleading provider surface remains: {forbidden}")
    if source.count("trait ContractProvider") != 1:
        fail("provider variation must have exactly one application port")
    provider_source = (ROOT / "src/provider.rs").read_text(encoding="utf-8")
    draft_source = (ROOT / "src/draft.rs").read_text(encoding="utf-8")
    if "Vec<Box<dyn ContractProvider" in provider_source or "providers:" in provider_source:
        fail("provider adapter must not contain a fallback chain")
    for application_symbol in [
        "enum DraftResponse", "pub(crate) fn draft(", "compile_prompt",
    ]:
        if application_symbol in provider_source:
            fail(f"provider adapter still owns application orchestration: {application_symbol}")
        if application_symbol not in draft_source:
            fail(f"draft application boundary is incomplete: {application_symbol}")
    if "Command::new(&self.executable)" not in (ROOT / "src/provider.rs").read_text(encoding="utf-8"):
        fail("command adapter does not execute the selected provider")
    if "stdin.write_all" not in (ROOT / "src/provider.rs").read_text(encoding="utf-8"):
        fail("command adapter lost bounded stdin transport")
    if "spawn_reporting" not in provider_source:
        fail("provider deadline does not cover stdin backpressure")
    if "recv_timeout" not in provider_source:
        fail("provider pipe drain is not bounded by a deadline")

    vendor_paths = [path.relative_to(ROOT / "vendor/vergerail").as_posix() for path in (ROOT / "vendor/vergerail").rglob("*")]
    if any(path.startswith(".git/") or path == ".git" for path in vendor_paths):
        fail("vendored provider contains Git metadata")
    if any("ifsc" in path.lower() for path in vendor_paths):
        fail("unrelated upstream product artifacts remain in vendored provider")


def verify_ui() -> None:
    html = (ROOT / "ui/index.html").read_text(encoding="utf-8")
    inventory = HtmlInventory(); inventory.feed(html)
    duplicates = sorted(item for item, count in Counter(inventory.ids).items() if count > 1)
    if duplicates:
        fail(f"duplicate HTML ids: {duplicates}")
    if set(inventory.assets) != {"/app.css", "/app.js"}:
        fail(f"unexpected UI assets: {inventory.assets}")
    required_ids = {
        "main-content", "prompt-panel-title", "prompt-empty", "conversation",
        "question-actions", "composer", "message-input", "send-button",
        "error-panel", "error-list", "result", "result-title", "new-conversation",
        "fixture-notice", "copy-prompt", "download-prompt", "prompt-search",
        "prompt-search-count", "workflow-title", "mode-stage", "mode-general",
        "stage-picker-toggle", "stage-picker-close",
        "stage-title", "stage-summary", "stage-map", "stage-detail", "stage-guidance",
        "release-permission", "release-approval",
        "library-title", "library-count", "library-search", "library-empty", "library-list",
        "prompt-output", "toast", "prompt-type", "prompt-case", "rerender-prompt", "rendering-info",
    }
    if missing := sorted(required_ids - set(inventory.ids)):
        fail(f"chat UI missing IDs: {missing}")
    retired_ui_ids = {"step-heading", "progress-text", "next-button", "back-button", "review-panel", "compile-button", "mental-model-list"}
    if present := sorted(retired_ui_ids & set(inventory.ids)):
        fail(f"fixed-step UI remains: {present}")
    if any(asset.startswith(("http://", "https://", "//")) for asset in inventory.assets):
        fail("UI contains remote assets")

    styles = (ROOT / "ui/app.css").read_text(encoding="utf-8").lower()
    for forbidden in ["#5a4bd4", "#7768e9", "#4334b2", "#efedff", "purple"]:
        if forbidden in styles:
            fail(f"deprecated purple visual token remains: {forbidden}")
    if "--cloud-dancer:" not in styles:
        fail("current-year neutral color token is missing from the UI")

    javascript = (ROOT / "ui/app.js").read_text(encoding="utf-8")
    selectors = set(re.findall(r"\$\('#([^']+)'\)", javascript))
    if missing := sorted(selectors - set(inventory.ids)):
        fail(f"JavaScript references missing IDs: {missing}")
    for forbidden in [
        "PROFILES", "PROFILE_KEYWORDS", "inferTaskProfile", "deriveInterview",
        "buildContractFromConversation", "recommendMentalModels", "contractFor(",
        "eval(", "new Function(", "innerHTML",
    ]:
        if forbidden in javascript:
            fail(f"duplicate/unsafe browser domain logic remains: {forbidden}")
    for required in [
        "fetch('/api/profiles'", "fetch('/api/compile'", "fetch('/api/draft'", "fetch('/api/stages'", "fetch('/api/prompts'", "currentContract", "suggestedAnswers", "test-fixture",
        "state.messages.pop()", "elements.input.value = text",
    ]:
        if required not in javascript:
            fail(f"provider-backed UI behavior missing: {required}")
    if re.search(r"https?://", javascript):
        fail("UI JavaScript contains a remote URL")


def verify_source_hygiene() -> None:
    rust_files = sorted((ROOT / "src").rglob("*.rs"))
    for path in rust_files:
        scan_rust_delimiters(path)
    debris = [
        path.relative_to(ROOT).as_posix()
        for path in ROOT.rglob("*")
        if path.name in {".DS_Store", "__MACOSX"}
        and not any(part in EXCLUDED_PARTS for part in path.relative_to(ROOT).parts)
    ]
    if debris:
        fail(f"generated/platform debris remains: {debris[:10]}")

    local_runner = (ROOT / "scripts/run-local.sh").read_text(encoding="utf-8")
    if 'ROOT/target/release' in local_runner:
        fail("local runner writes build output into the checkout")
    if 'CARGO_TARGET_DIR' not in local_runner or 'PROMPT_CONTRACT_BUILD_DIR' not in local_runner:
        fail("local runner does not provide an external build cache")
    if "scripts/run-local.sh ask" not in local_runner or "configure_live_provider" not in local_runner:
        fail("local runner does not expose the configured easy ask path")
    if 'exec "$BIN" experiment "$@"' not in local_runner:
        fail("local runner does not expose the Rust experiment path")
    freshness_start = local_runner.find("require_binary() {")
    freshness_end = local_runner.find("configure_live_provider() {")
    freshness_guard = local_runner[freshness_start:freshness_end]
    freshness_inputs = [
        '"$ROOT/src"', '"$ROOT/schemas"', '"$ROOT/examples"',
        '"$ROOT/prompts"', '"$ROOT/ui"', '"$ROOT/scripts"',
        '"$ROOT/vendor/vergerail"',
    ]
    if (
        freshness_start < 0
        or freshness_end <= freshness_start
        or 'find "$ROOT/src"' not in freshness_guard
        or any(path not in freshness_guard for path in freshness_inputs)
    ):
        fail("local runner does not rebuild when source inputs are newer than the binary")
    for command in [
        'exec "$BIN" ask --provider "$PROVIDER_BIN" "$@"',
        'exec "$BIN" mcp --provider "$PROVIDER_BIN"',
        'exec "$BIN" ui --provider "$PROVIDER_BIN" "$@"',
    ]:
        if command not in local_runner:
            fail(f"local runner does not pin the real sibling provider: {command}")

    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    if "### Easy natural-language ask" not in readme or "scripts/run-local.sh ask" not in readme:
        fail("README does not lead with the easy ask path")

    verifier = (ROOT / "scripts/verify.sh").read_text(encoding="utf-8")
    if "export PYTHONDONTWRITEBYTECODE=1" not in verifier:
        fail("full verifier may leave repository-local Python bytecode caches")
    adapter = (ROOT / "src/bin/prompt-contract-vergerail.rs").read_text(encoding="utf-8")
    if (
        "resolve_codex_home" not in adapter
        or "canonical_application_home" not in adapter
        or "canonical == &codex_home" not in adapter
        or "prompt-contract/codex-home" not in adapter
        or adapter.count(".with_auth_file_seed()") != 2
    ):
        fail("provider adapter lost its canonical private auth-file bootstrap")
    portable = (ROOT / "scripts/verify-static.sh").read_text(encoding="utf-8")
    if "scripts/verify-static.sh" not in verifier or "python3 scripts/prompt_quality_eval_test.py" not in portable:
        fail("full verifier must reach the recorded-response evaluator tests through the portable gate")
    if "python3 scripts/verify_prompt_profiles.py" not in portable:
        fail("portable gate does not check profile/schema/source integrity")
    if 'python3 scripts/verify_prompt_profiles.py --binary "$BIN"' not in verifier:
        fail("full gate does not execute the real profile compiler matrix")
    if 'experiment compare examples/quality/prompt-experiment.json' not in verifier:
        fail("full verifier does not exercise Rust prompt outcome experiments")
    if 'experiment fragments examples/quality/prompt-fragments.json' not in verifier:
        fail("full verifier does not exercise Rust prompt fragment analysis")
    if 'experiment propose examples/quality/prompt-fragments.json' not in verifier:
        fail("full verifier does not exercise Rust prompt proposals")
    if "python3 scripts/verify_stage_program.py" not in verifier:
        fail("full verifier does not exercise the repo-owned stage-program verifier")
    evaluator = (ROOT / "scripts/prompt_quality_eval.py").read_text(encoding="utf-8")
    if 'with Path(sys.argv[1]).open(encoding="utf-8") as response_file' not in evaluator:
        fail("authenticated evaluator lost its optional DRAFT_RESPONSE.json input")

    maintained = [
        *ROOT.glob("*.md"), *ROOT.glob("*.toml"), ROOT / "REVISION",
        *(ROOT / "docs").glob("*.md"), *(ROOT / "scripts").glob("*.py"),
        *(ROOT / "scripts").glob("*.sh"), *(ROOT / "src").rglob("*.rs"), *(ROOT / "ui").glob("*.*"),
    ]
    stale: list[str] = []
    absolute_docs: list[str] = []
    for path in maintained:
        if not path.is_file(): continue
        text = path.read_text(encoding="utf-8", errors="ignore")
        retired_product = "promptContract " + "4.0.0"
        retired_revision = "prompt-contract-" + "4.0.0"
        if retired_product in text or retired_revision in text:
            stale.append(path.relative_to(ROOT).as_posix())
        if path.suffix == ".md" and any(prefix in text for prefix in ["/mnt/data/", "/Users/", "C:\\Users\\"]):
            absolute_docs.append(path.relative_to(ROOT).as_posix())
    if stale:
        fail(f"stale 4.0.0 current-state references remain: {stale}")
    if absolute_docs:
        fail(f"environment-specific document paths remain: {absolute_docs}")


def main() -> int:
    revision, packaged = verify_package_identity()
    verify_schemas()
    verify_product_boundaries()
    verify_ui()
    verify_source_hygiene()
    print(f"PASS static: {revision} package identity and provider boundary" + ("; delivery metadata verified" if packaged else ""))
    print("PASS static: canonical contract, provider protocol, envelope, draft, outcome, experiment schemas")
    print("PASS static: one provider port, command adapter, Vergerail adapter, no registry")
    print("PASS static: chat UI delegates interpretation to provider and recovers failed turns")
    print("PASS static: source hygiene and Rust lexical delimiters")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"FAIL static: {error}", file=sys.stderr)
        raise SystemExit(1)
