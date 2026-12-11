#!/usr/bin/env python3
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import stat
import subprocess
import tempfile
import tomllib
import zipfile
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
ARCHIVE_ROOT = PurePosixPath("promptContract")
FIXED_TIME = (2026, 9, 5, 0, 0, 0)
EXCLUDED_PARTS = {
    ".git",
    ".gjc",
    "target",
    "dist",
    "node_modules",
    "__pycache__",
    ".pytest_cache",
    "__MACOSX",
}
EXCLUDED_NAMES = {".DS_Store", "FILE-MANIFEST.json", "SHA256SUMS.txt"}
EXCLUDED_SUFFIXES = {".pyc", ".zip"}


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def source_files() -> list[Path]:
    files: list[Path] = []
    for path in ROOT.rglob("*"):
        if not path.is_file():
            continue
        rel = path.relative_to(ROOT)
        if any(part in EXCLUDED_PARTS for part in rel.parts):
            continue
        if path.name in EXCLUDED_NAMES or path.suffix in EXCLUDED_SUFFIXES:
            continue
        files.append(path)
    return sorted(files, key=lambda item: item.relative_to(ROOT).as_posix())


def normalized_mode(path: Path) -> int:
    return 0o755 if path.stat().st_mode & stat.S_IXUSR else 0o644


def stage_tree(stage: Path) -> list[dict[str, object]]:
    records: list[dict[str, object]] = []
    for source in source_files():
        rel = source.relative_to(ROOT)
        destination = stage / rel
        destination.parent.mkdir(parents=True, exist_ok=True)
        data = source.read_bytes()
        destination.write_bytes(data)
        mode = normalized_mode(source)
        destination.chmod(mode)
        records.append(
            {
                "path": rel.as_posix(),
                "bytes": len(data),
                "sha256": sha256_bytes(data),
                "mode": f"{mode:04o}",
            }
        )

    manifest = {
        "format": "prompt-contract-file-manifest/1",
        "revision": (ROOT / "REVISION").read_text(encoding="utf-8").strip(),
        "payload_files": len(records),
        "files": records,
    }
    (stage / "FILE-MANIFEST.json").write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    (stage / "SHA256SUMS.txt").write_text(
        "".join(f"{record['sha256']}  {record['path']}\n" for record in records),
        encoding="utf-8",
    )
    return records


def write_zip(stage: Path, output: Path) -> None:
    files = sorted(path for path in stage.rglob("*") if path.is_file())
    with zipfile.ZipFile(output, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for path in files:
            rel = PurePosixPath(path.relative_to(stage).as_posix())
            info = zipfile.ZipInfo(str(ARCHIVE_ROOT / rel), date_time=FIXED_TIME)
            mode = normalized_mode(path)
            info.external_attr = (stat.S_IFREG | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, path.read_bytes())


def verify_archive(archive_path: Path) -> dict[str, object]:
    with zipfile.ZipFile(archive_path) as archive:
        bad = archive.testzip()
        if bad is not None:
            raise RuntimeError(f"ZIP CRC failed at {bad}")
        names = archive.namelist()
        if len(names) != len(set(names)):
            raise RuntimeError("archive contains duplicate paths")
        for name in names:
            path = PurePosixPath(name)
            if path.is_absolute() or ".." in path.parts:
                raise RuntimeError(f"unsafe archive path: {name}")
            if not path.parts or path.parts[0] != str(ARCHIVE_ROOT):
                raise RuntimeError(f"entry is outside archive root: {name}")
            if any(part in EXCLUDED_PARTS for part in path.parts):
                raise RuntimeError(f"excluded debris in archive: {name}")

    with tempfile.TemporaryDirectory(prefix="prompt-contract-clean-") as temp_dir:
        extraction = Path(temp_dir)
        with zipfile.ZipFile(archive_path) as archive:
            for info in archive.infolist():
                destination = Path(archive.extract(info, extraction))
                if not info.is_dir():
                    destination.chmod((info.external_attr >> 16) & 0o777)
        root = extraction / ARCHIVE_ROOT
        manifest = json.loads((root / "FILE-MANIFEST.json").read_text(encoding="utf-8"))
        records = manifest.get("files")
        if not isinstance(records, list):
            raise RuntimeError("FILE-MANIFEST.json has no files array")
        expected_paths = {record["path"] for record in records}
        actual_payload = {
            path.relative_to(root).as_posix()
            for path in root.rglob("*")
            if path.is_file() and path.name not in {"FILE-MANIFEST.json", "SHA256SUMS.txt"}
        }
        if actual_payload != expected_paths:
            missing = sorted(expected_paths - actual_payload)
            extra = sorted(actual_payload - expected_paths)
            raise RuntimeError(f"payload inventory mismatch: missing={missing[:5]} extra={extra[:5]}")

        for record in records:
            path = root / record["path"]
            data = path.read_bytes()
            if len(data) != record["bytes"]:
                raise RuntimeError(f"size mismatch: {record['path']}")
            if sha256_bytes(data) != record["sha256"]:
                raise RuntimeError(f"SHA-256 mismatch: {record['path']}")
            actual_mode = f"{normalized_mode(path):04o}"
            if actual_mode != record["mode"]:
                raise RuntimeError(f"mode mismatch: {record['path']}")

        sums: dict[str, str] = {}
        for line in (root / "SHA256SUMS.txt").read_text(encoding="utf-8").splitlines():
            digest, rel = line.split("  ", 1)
            if rel in sums:
                raise RuntimeError(f"duplicate SHA256SUMS path: {rel}")
            sums[rel] = digest
        manifest_sums = {record["path"]: record["sha256"] for record in records}
        if sums != manifest_sums:
            raise RuntimeError("SHA256SUMS.txt does not match FILE-MANIFEST.json")

        environment = os.environ.copy()
        environment["PYTHONDONTWRITEBYTECODE"] = "1"
        verification = subprocess.run(
            ["bash", "scripts/verify-static.sh"],
            cwd=root,
            env=environment,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            check=False,
            timeout=120,
        )
        if verification.returncode != 0:
            raise RuntimeError(
                "clean extraction portable verification failed: "
                + (verification.stderr or verification.stdout).strip()
            )

        return {
            "archive_sha256": sha256_file(archive_path),
            "archive_bytes": archive_path.stat().st_size,
            "archive_entries": len(actual_payload) + 2,
            "payload_files": len(records),
            "revision": manifest["revision"],
            "crc": "PASS",
            "clean_extraction": "PASS",
            "manifest": "PASS",
            "clean_portable_verification": "PASS",
        }


def main() -> int:
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    version = cargo["package"]["version"]
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "output",
        nargs="?",
        default=str(ROOT / "dist" / f"promptContract-{version}.zip"),
    )
    parser.add_argument(
        "--sync-root-metadata",
        action="store_true",
        help="replace root FILE-MANIFEST.json and SHA256SUMS.txt with this build",
    )
    args = parser.parse_args()
    output = Path(args.output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="prompt-contract-package-") as temp_dir:
        temp = Path(temp_dir)
        stage = temp / "stage"
        stage.mkdir()
        stage_tree(stage)
        first = temp / "first.zip"
        second = temp / "second.zip"
        write_zip(stage, first)
        write_zip(stage, second)
        first_sha = sha256_file(first)
        second_sha = sha256_file(second)
        if first_sha != second_sha or first.read_bytes() != second.read_bytes():
            raise RuntimeError("deterministic archive check failed")
        verification = verify_archive(first)
        # shutil.move renames within one filesystem and copies across them, so
        # a temporary directory on another volume (tmpfs /tmp, custom TMPDIR)
        # does not fail the run after all the work is already done.
        shutil.move(str(first), str(output))
        if args.sync_root_metadata:
            shutil.copy2(stage / "FILE-MANIFEST.json", ROOT / "FILE-MANIFEST.json")
            shutil.copy2(stage / "SHA256SUMS.txt", ROOT / "SHA256SUMS.txt")

    verification["output"] = str(output)
    verification["deterministic_rebuild"] = "PASS"
    verification["root_metadata"] = "UPDATED" if args.sync_root_metadata else "UNCHANGED"
    print(json.dumps(verification, ensure_ascii=False, indent=2))
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, ValueError, KeyError) as error:
        print(f"FAIL package: {error}", file=os.sys.stderr)
        raise SystemExit(1)
