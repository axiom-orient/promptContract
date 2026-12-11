#!/usr/bin/env python3
from __future__ import annotations

import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path
from typing import Iterator

ROOT = Path(__file__).resolve().parents[1]
BINARY = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release/prompt-contract"
FIXTURE = ROOT / "scripts/provider_fixture.py"
try:
    from playwright.sync_api import sync_playwright
except ImportError:
    print("SKIP_ENV browser verification: Python Playwright is unavailable", file=sys.stderr)
    raise SystemExit(77)


def require(condition: bool, message: str) -> None:
    if not condition: raise AssertionError(message)


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return int(sock.getsockname()[1])


@contextmanager
def server(mode: str = "auto") -> Iterator[str]:
    port = free_port()
    with tempfile.TemporaryDirectory(prefix="prompt-contract-library-") as library:
        env = os.environ.copy()
        env["PROMPT_CONTRACT_FIXTURE_MODE"] = mode
        env["PROMPT_CONTRACT_LIBRARY_HOME"] = library
        process = subprocess.Popen(
            [str(BINARY), "ui", "--bind", f"127.0.0.1:{port}", "--no-open", "--provider", str(FIXTURE)],
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, env=env,
        )
        try:
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise AssertionError(f"UI exited early: {process.stderr.read()}")
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=0.2): break
                except OSError: time.sleep(0.05)
            else: raise AssertionError("UI did not become ready")
            yield f"http://127.0.0.1:{port}/"
        finally:
            process.terminate()
            try: process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill(); process.wait(timeout=5)


def launch(playwright):
    executable = os.environ.get("PROMPT_CONTRACT_CHROMIUM")
    if not executable:
        for candidate in (
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ):
            if Path(candidate).is_file():
                executable = candidate
                break
    if not executable:
        for command in ("google-chrome", "chromium", "chromium-browser", "microsoft-edge"):
            executable = shutil.which(command)
            if executable:
                break
    kwargs = {"headless": True}
    if executable: kwargs["executable_path"] = executable
    try: return playwright.chromium.launch(**kwargs)
    except Exception as error:
        print(
            "SKIP_ENV browser verification: Playwright browser is unavailable "
            f"(bundled Chromium is optional; set PROMPT_CONTRACT_CHROMIUM): {error}",
            file=sys.stderr,
        )
        raise SystemExit(77)


def no_horizontal_overflow(page) -> bool:
    return page.evaluate("document.documentElement.scrollWidth <= document.documentElement.clientWidth")


def main() -> int:
    with sync_playwright() as playwright:
        browser = launch(playwright)
        try:
            with server() as url:
                page = browser.new_page(viewport={"width": 1280, "height": 900})
                page.goto(url, wait_until="domcontentloaded")
                require(page.locator("#page-title").is_visible(), "intent chat title missing")
                require(page.locator("#prompt-panel-title").is_visible(), "prompt panel title missing")
                require(page.locator("#prompt-empty").is_visible(), "prompt empty state missing")
                page.locator("#mode-stage").click()
                require(page.locator("#stage-map .stage-card").count() == 8, "development work choices missing")
                require(page.locator("#stage-picker").is_visible(), "desktop stage navigation missing")
                page.locator("#library-search").focus()
                require(page.locator("#stage-map").is_hidden(), "search focus did not collapse stage navigation")
                page.locator("#library-search").press("Tab")
                page.locator("#stage-map").wait_for(state="visible")
                require(page.locator("#stage-map").is_visible(), "search blur did not restore stage navigation")
                page.locator("#mode-general").click()
                require(page.locator("#stage-map").is_hidden(), "general mode did not hide stage context")
                page.locator("#mode-stage").click()
                require(page.locator("#stage-map .stage-card").count() == 8, "stage mode did not restore stage map")
                page.locator('#stage-map .stage-card[data-stage-id="build"]').click()
                require("작은 구현" in page.locator("#stage-summary").inner_text(), "selected stage is not shown in compact control")
                prompt_box = page.locator(".prompt-panel").bounding_box()
                chat_box = page.locator(".chat-panel").bounding_box()
                require(prompt_box and chat_box and prompt_box["x"] < chat_box["x"], "prompt panel is not on the left")
                page.locator("#message-input").fill("파일 큐 중복 실행 문제를 고치고 재시작 복구 테스트까지 통과시켜줘.")
                page.locator("#send-button").click()
                page.locator("#question-actions button").first.wait_for(state="visible")
                require("완료" in page.locator("#conversation").inner_text(), "provider question not rendered")
                page.locator("#question-actions button").first.click()
                page.locator("#result").wait_for(state="visible")
                require(page.locator("#prompt-empty").is_hidden(), "prompt empty state was not replaced")
                require(page.locator("#prompt-output").inner_text().startswith("# "), "compiled prompt missing")
                require(page.locator("#message-input").get_attribute("placeholder") == "수정할 내용을 적으세요", "compiled result retained answer placeholder")
                require("실제 LLM 생성 결과가 아닙니다" in page.locator("#fixture-notice").inner_text(), "fixture result is not visibly identified")
                require(page.locator("#library-list .library-card").count() == 1, "saved prompt library missing")
                page.locator("#prompt-search").fill("Goal")
                require("개 일치" in page.locator("#prompt-search-count").inner_text(), "prompt search count missing")
                require(page.locator("#prompt-output mark").count() > 0, "prompt search highlight missing")
                page.locator("#library-search").fill("충돌")
                page.locator("#library-list .library-card").first.click()
                require(page.locator("#prompt-search").input_value() == "", "history selection did not clear search")
                require(no_horizontal_overflow(page), "desktop horizontal overflow")
                with page.expect_download() as download_info:
                    page.locator("#download-prompt").click()
                require(download_info.value.suggested_filename == "development-contract.md", "download filename drifted")
                page.set_viewport_size({"width": 390, "height": 844})
                require(no_horizontal_overflow(page), "mobile horizontal overflow")
                page.locator("#stage-picker-toggle").click()
                require(page.locator("#stage-picker").is_visible(), "mobile stage navigation did not open below header")
                page.locator("#stage-picker-close").click()
                require(page.locator("#stage-picker").is_hidden(), "mobile stage navigation did not close")
                page.locator("#new-conversation").click()
                require(page.locator("#result").is_hidden(), "reset did not clear result")
                require(page.locator("#prompt-empty").is_visible(), "reset did not restore prompt empty state")
                require(page.locator("#stage-map .stage-card").count() == 8, "reset removed stage map")
                page.reload(wait_until="domcontentloaded")
                require(page.locator("#result").is_hidden(), "result should start closed after reload")
                require(page.locator("#library-list .library-card").count() == 1, "saved prompt did not persist across reload")
                page.locator("#library-list .library-card").first.click()
                require(page.locator("#result").is_visible(), "saved prompt could not be reused")
                require(page.locator("#result-title").inner_text() == "작은 구현", "saved prompt stage title missing")
                require(page.locator("#message-input").get_attribute("placeholder") == "수정할 내용을 적으세요", "saved prompt reuse retained initial placeholder")
                require(page.locator("#send-button").inner_text() == "수정 반영", "saved prompt reuse retained create action")
                page.close()

            with server("error") as url:
                page = browser.new_page(viewport={"width": 1024, "height": 768})
                page.goto(url, wait_until="domcontentloaded")
                original = "실패 복구 경로를 검증해줘."
                page.locator("#message-input").fill(original)
                page.locator("#send-button").click()
                page.locator("#error-panel").wait_for(state="visible")
                require(page.locator("#message-input").input_value() == original, "failed provider request was not restored")
                require(page.locator("#conversation .user-message").count() == 0, "failed turn polluted conversation state")
                page.close()

            with server() as url:
                page = browser.new_page(viewport={"width": 1024, "height": 768})
                page.goto(url, wait_until="domcontentloaded")
                page.route("**/api/draft", lambda route: route.abort())
                original = "서버 연결 중단 안내를 검증해줘."
                page.locator("#message-input").fill(original)
                page.locator("#send-button").click()
                page.locator("#error-panel").wait_for(state="visible")
                require("로컬 UI 서버에 연결할 수 없습니다" in page.locator("#error-panel").inner_text(), "network failure guidance missing")
                require(page.locator("#message-input").input_value() == original, "network failure did not restore input")
                page.close()
        finally:
            browser.close()
    print("PASS browser: development work selection → provider interview → compiled result, prompt search, persistent library reuse, download, reset, desktop/mobile layout")
    print("PASS browser: provider failure restores input and preserves alternating conversation")
    print("PASS browser: network failure gives local-server guidance and restores input")
    return 0


if __name__ == "__main__":
    try: raise SystemExit(main())
    except AssertionError as error:
        print(f"FAIL browser: {error}", file=sys.stderr)
        raise SystemExit(1)
