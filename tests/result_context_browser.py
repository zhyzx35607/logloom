#!/usr/bin/env python3
"""Exercise result context rendering and source isolation in a real browser."""

import argparse
import os
import queue
import re
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from urllib.parse import urlsplit, urlunsplit


ROOT = Path(__file__).resolve().parents[1]
TARGET_MARKER = "RESULT_CONTEXT_TARGET_7F3A"
LATE_WORKER_MARKER = "WORKER_LATE_ISOLATION_9C2D"
LATE_WORKER_LINE = f"2026-12-16T10:00:04Z INFO {LATE_WORKER_MARKER}"
SERVICE_LINES = [
    "2026-12-16T10:00:01Z INFO SERVICE_CONTEXT_BEFORE",
    f"2026-12-16T10:00:02Z INFO {TARGET_MARKER}",
    "2026-12-16T10:00:03Z INFO SERVICE_CONTEXT_AFTER",
]
WORKER_LINES = [
    "2026-12-16T10:00:01Z INFO WORKER_CONTEXT_BEFORE",
    "2026-12-16T10:00:02Z INFO WORKER_CONTEXT_MIDDLE",
    "2026-12-16T10:00:03Z INFO WORKER_CONTEXT_AFTER",
]


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_BINARY", ROOT / "target/debug/logloom")),
        help="path to a built Logloom binary",
    )
    parser.add_argument(
        "--artifact-dir",
        type=Path,
        default=Path("tests/acceptance"),
        help="directory for the acceptance screenshot",
    )
    parser.add_argument("--timeout", type=float, default=25.0, help="startup and browser timeout in seconds")
    return parser.parse_args()


def resolve_path(path):
    if not path.is_absolute():
        path = ROOT / path
    return path.resolve()


def start_server(binary, directory, timeout):
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError(f"Logloom binary is missing or not executable: {binary}")

    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(directory / "bookmarks.json")
    environment["LOGLOOM_SAVED_SEARCHES"] = str(directory / "saved-searches.json")
    process = subprocess.Popen(
        [str(binary), "--follow", "service.log", "worker.log", "--no-open"],
        cwd=directory,
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
    )
    output = queue.Queue()

    def collect_output():
        for line in process.stdout:
            output.put(line.rstrip())

    threading.Thread(target=collect_output, daemon=True).start()
    startup_lines = []
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            line = output.get(timeout=0.1)
            startup_lines.append(line)
            match = re.search(r"https?://127\.0\.0\.1:\d+(?:/[^\s]*)?", line)
            if match:
                parsed = urlsplit(match.group(0))
                base_url = urlunsplit((parsed.scheme, parsed.netloc, parsed.path, parsed.query, ""))
                return process, base_url
        except queue.Empty:
            if process.poll() is not None:
                break
    stop_server(process)
    raise RuntimeError("Logloom server did not start:\n" + "\n".join(startup_lines))


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=4)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=4)


def assert_no_browser_errors(console_errors, page_errors, server_errors):
    if console_errors or page_errors or server_errors:
        raise AssertionError(
            "browser errors detected: "
            f"console={console_errors}, page={page_errors}, HTTP 5xx={server_errors}"
        )


def run_browser_checks(base_url, directory, screenshot_path, timeout):
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("Playwright is required; install the Python playwright package") from error

    console_errors = []
    page_errors = []
    server_errors = []
    timeout_ms = int(timeout * 1000)

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            page = browser.new_page(viewport={"width": 1440, "height": 1000})
            page.set_default_timeout(timeout_ms)
            page.on("console", lambda message: console_errors.append(message.text) if message.type == "error" else None)
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on(
                "response",
                lambda response: server_errors.append(f"{response.status} {response.url}")
                if response.status >= 500
                else None,
            )
            page.route("**/favicon.ico", lambda route: route.fulfill(status=204, body=""))
            page.goto(base_url, wait_until="networkidle", timeout=timeout_ms)
            expect(page.locator("#tail-button")).to_have_attribute("aria-pressed", "true")

            query = page.locator("#query-input")
            query.fill(TARGET_MARKER)
            card = page.locator("#results-list .log-card")
            expect(card).to_have_count(1)
            expect(card.locator(".log-message")).to_contain_text(TARGET_MARKER)
            expect(card.locator(".log-source")).to_have_text("service.log")
            expect(card.locator(".log-line")).to_have_text("#2")
            expect(card.locator(".expand-hint > span").first).to_have_text("查看前后文")
            expect(card.locator(".expand-hint")).to_have_accessible_name("查看前后文")

            card.locator(".expand-hint").click()
            expect(card.locator(".log-row")).to_have_attribute("aria-expanded", "true")
            expect(card.locator(".log-row")).to_have_accessible_name("收起 INFO 日志前后文")
            expect(card.locator(".expand-hint > span").first).to_have_text("收起前后文")
            expect(card.locator(".expand-hint")).to_have_accessible_name("收起前后文")
            expect(card.locator(".result-context-heading")).to_be_visible()
            expect(card.locator(".result-context-heading > div > span")).to_have_text("来源文件：service.log")
            expect(card.locator(".result-context-heading")).to_contain_text("匹配行：第 2 行")
            expect(card.locator(".result-context-number")).to_have_text(["第 1 行", "第 2 行", "第 3 行"])
            expect(card.locator(".result-context-raw")).to_have_text(SERVICE_LINES)
            expect(card.locator(".result-context-line.is-match")).to_have_count(1)
            expect(card.locator(".result-context-line.is-match .result-context-raw")).to_have_text(SERVICE_LINES[1])

            card.locator(".expand-hint").click()
            expect(card.locator(".log-row")).to_have_attribute("aria-expanded", "false")
            expect(card.locator(".log-row")).to_have_accessible_name("查看 INFO 日志前后文")
            expect(card.locator(".expand-hint > span").first).to_have_text("查看前后文")
            expect(card.locator(".expand-hint")).to_have_accessible_name("查看前后文")
            expect(card.locator(".result-context-heading")).to_have_count(0)
            expect(query).to_have_value(TARGET_MARKER)
            expect(page.locator("#results-list .log-card")).to_have_count(1)
            expect(card.locator(".log-message")).to_contain_text(TARGET_MARKER)

            append_worker_marker(directory)
            query.fill(LATE_WORKER_MARKER)
            expect(page.locator("#results-list .log-card")).to_have_count(1)
            expect(card.locator(".log-message")).to_contain_text(LATE_WORKER_MARKER)
            expect(card.locator(".log-source")).to_have_text("worker.log")
            expect(card.locator(".log-line")).to_have_text("#4")
            card.locator(".expand-hint").click()
            expect(card.locator(".result-context-heading > div > span")).to_have_text("来源文件：worker.log")
            expect(card.locator(".result-context-heading")).to_contain_text("匹配行：第 4 行")
            expect(card.locator(".result-context-number")).to_have_text(["第 1 行", "第 2 行", "第 3 行", "第 4 行"])
            expect(card.locator(".result-context-raw")).to_have_text(WORKER_LINES + [LATE_WORKER_LINE])
            expect(card.locator(".result-context-line.is-match .result-context-raw")).to_have_text(LATE_WORKER_LINE)

            query.fill(TARGET_MARKER)
            expect(page.locator("#results-list .log-card")).to_have_count(1)
            expect(card.locator(".log-source")).to_have_text("service.log")
            expect(card.locator(".log-line")).to_have_text("#2")
            card.locator(".expand-hint").click()
            expect(card.locator(".result-context-heading > div > span")).to_have_text("来源文件：service.log")
            expect(card.locator(".result-context-number")).to_have_text(["第 1 行", "第 2 行", "第 3 行"])
            expect(card.locator(".result-context-raw")).to_have_text(SERVICE_LINES)
            context_text = " ".join(card.locator(".result-context-raw").all_text_contents())
            assert LATE_WORKER_MARKER not in context_text
            assert_no_browser_errors(console_errors, page_errors, server_errors)
            screenshot_path.parent.mkdir(parents=True, exist_ok=True)
            card.screenshot(path=screenshot_path)
        finally:
            browser.close()


def append_worker_marker(directory):
    worker_path = directory / "worker.log"
    with worker_path.open("a", encoding="utf-8") as output:
        output.write(f"{LATE_WORKER_LINE}\n")


def run_test(binary, artifact_dir, timeout):
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("Playwright is required; install the Python playwright package") from error

    with tempfile.TemporaryDirectory(prefix="logloom-result-context-browser-") as temporary_dir:
        directory = Path(temporary_dir)
        (directory / "service.log").write_text("\n".join(SERVICE_LINES) + "\n", encoding="utf-8")
        (directory / "worker.log").write_text("\n".join(WORKER_LINES) + "\n", encoding="utf-8")
        process = None
        try:
            process, base_url = start_server(binary, directory, timeout)
            run_browser_checks(base_url, directory, artifact_dir / "result-context-browser.png", timeout)
        finally:
            stop_server(process)


def main():
    args = parse_args()
    binary = resolve_path(args.binary)
    artifact_dir = resolve_path(args.artifact_dir)
    try:
        run_test(binary, artifact_dir, args.timeout)
    except Exception as error:
        print(f"Result context browser acceptance failed: {error}", file=sys.stderr)
        return 1
    print("Browser acceptance passed: result context rendering and source isolation.")
    print(f"Screenshot: {artifact_dir / 'result-context-browser.png'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
