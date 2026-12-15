#!/usr/bin/env python3
"""Exercise live filtered tailing, file truncation recovery, and stop control."""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.parse import urlencode
from urllib.request import urlopen


ROOT = Path(__file__).resolve().parents[1]
QUERY = "live-filter-smoke"
ROTATION_STATUS = re.compile(r"截断|轮转|重置|重新读取|重新载入|文件变化")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="path to the logloom binary")
    parser.add_argument("--binary", dest="binary_option", type=Path, help="path to the logloom binary")
    parser.add_argument("--timeout", type=float, default=25, help="startup and browser timeout in seconds")
    return parser.parse_args()


def resolve_binary(args: argparse.Namespace) -> Path:
    if args.binary is not None and args.binary_option is not None:
        raise SystemExit("specify the binary either positionally or with --binary, not both")
    configured = args.binary_option or args.binary
    if configured is not None:
        candidates = [configured]
    elif os.environ.get("LOGLOOM_BINARY"):
        candidates = [Path(os.environ["LOGLOOM_BINARY"])]
    else:
        target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target_dir.is_absolute():
            target_dir = ROOT / target_dir
        name = "logloom.exe" if os.name == "nt" else "logloom"
        candidates = [target_dir / "debug" / name, target_dir / "release" / name]

    for candidate in candidates:
        if not candidate.is_absolute():
            candidate = Path.cwd() / candidate
        candidate = candidate.resolve()
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate
    raise SystemExit(f"logloom binary not found or not executable: {', '.join(map(str, candidates))}")


def make_record(level: str, message: str, minute: int) -> str:
    return json.dumps(
        {
            "timestamp": f"2026-12-15T10:{minute:02d}:00Z",
            "level": level,
            "message": message,
        },
        ensure_ascii=False,
    )


def append_record(path: Path, level: str, message: str, minute: int) -> None:
    with path.open("a", encoding="utf-8") as output:
        output.write(make_record(level, message, minute) + "\n")


def fetch_json(base_url: str, endpoint: str, query: dict[str, str]) -> dict:
    with urlopen(f"{base_url}{endpoint}?{urlencode(query)}", timeout=10) as response:
        if response.status != 200:
            raise AssertionError(f"{endpoint} returned HTTP {response.status}")
        return json.loads(response.read().decode("utf-8"))


def stop_server(process: subprocess.Popen) -> None:
    if process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def visible_messages(page) -> list[str]:
    return page.locator("#results-list .log-card .log-message").all_inner_texts()


def wait_for_messages(page, expected: list[str], timeout_ms: int) -> None:
    page.wait_for_function(
        "expected => JSON.stringify([...document.querySelectorAll('#results-list .log-card .log-message')]"
        ".map(node => node.innerText.trim())) === JSON.stringify(expected)",
        arg=expected,
        timeout=timeout_ms,
    )


def check_browser(base_url: str, log_path: Path, timeout: float) -> None:
    try:
        from playwright.sync_api import sync_playwright
    except ImportError as error:
        raise RuntimeError("Playwright for Python is required; install it with `python3 -m pip install playwright`.") from error

    tail_requests: list[str] = []
    console_errors: list[str] = []
    page_errors: list[str] = []
    server_errors: list[str] = []
    timeout_ms = int(timeout * 1000)
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            page = browser.new_page()
            page.set_default_timeout(timeout_ms)
            page.on(
                "console",
                lambda message: console_errors.append(message.text)
                if message.type == "error"
                else None,
            )
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on(
                "response",
                lambda response: server_errors.append(f"HTTP {response.status} {response.url}")
                if response.status >= 500
                else None,
            )
            page.on(
                "request",
                lambda request: tail_requests.append(request.url)
                if "/api/tail?" in request.url
                else None,
            )
            page.goto(f"{base_url}/?follow=1", wait_until="networkidle", timeout=timeout_ms)
            page.locator("#tail-button[aria-pressed='true']").wait_for()
            page.locator("#query-input").fill(QUERY)
            page.locator("#level-filter option[value='ERROR']").wait_for(state="attached")
            page.locator("#level-filter").select_option("ERROR")

            initial = [f"{QUERY} initial-match"]
            wait_for_messages(page, initial, timeout_ms)

            append_record(log_path, "ERROR", f"{QUERY} appended-match", 2)
            append_record(log_path, "INFO", f"{QUERY} wrong-level", 3)
            append_record(log_path, "ERROR", "different-query wrong-query", 4)
            expected_after_append = [*initial, f"{QUERY} appended-match"]
            wait_for_messages(page, expected_after_append, timeout_ms)
            if any("wrong-level" in message or "wrong-query" in message for message in visible_messages(page)):
                raise AssertionError("live results included a record outside the active query or level filter")

            log_path.write_text("", encoding="utf-8")
            page.wait_for_function(
                "pattern => new RegExp(pattern).test(document.querySelector('#index-status')?.textContent || '')",
                arg=ROTATION_STATUS.pattern,
                timeout=timeout_ms,
            )
            status = page.locator("#index-status").inner_text()
            if not ROTATION_STATUS.search(status):
                raise AssertionError(f"truncation status was not visible in the index status: {status!r}")

            append_record(log_path, "ERROR", f"{QUERY} after-truncate", 5)
            expected_after_truncate = [*expected_after_append, f"{QUERY} after-truncate"]
            wait_for_messages(page, expected_after_truncate, timeout_ms)

            page.locator("#tail-button").click()
            page.locator("#tail-button[aria-pressed='false']").wait_for()
            page.get_by_text("实时追踪已停止", exact=True).wait_for()
            page.wait_for_timeout(1500)
            request_count_after_stop = len(tail_requests)
            result_count_after_stop = len(visible_messages(page))

            stopped_message = f"{QUERY} after-stop"
            append_record(log_path, "ERROR", stopped_message, 6)
            deadline = time.monotonic() + timeout
            indexed = False
            while time.monotonic() < deadline:
                search_result = fetch_json(base_url, "/api/search", {"q": stopped_message, "level": "ERROR"})
                if any(stopped_message in entry.get("message", "") for entry in search_result.get("results", [])):
                    indexed = True
                    break
                time.sleep(0.2)
            if not indexed:
                raise AssertionError("the backend did not index the record appended after stopping the UI tail")

            page.wait_for_timeout(2500)
            if len(visible_messages(page)) != result_count_after_stop:
                raise AssertionError("the UI displayed a record appended after real-time tracking stopped")
            if len(tail_requests) != request_count_after_stop:
                raise AssertionError("the UI resumed /api/tail polling after real-time tracking stopped")
        finally:
            browser.close()

    browser_failures = []
    if console_errors:
        browser_failures.append(f"console.error: {console_errors}")
    if page_errors:
        browser_failures.append(f"pageerror: {page_errors}")
    if server_errors:
        browser_failures.append(f"HTTP 5xx: {server_errors}")
    if browser_failures:
        raise AssertionError("browser smoke check found errors: " + "; ".join(browser_failures))


def main() -> int:
    args = parse_args()
    binary = resolve_binary(args)
    with tempfile.TemporaryDirectory(prefix="logloom-live-tail-smoke-") as temporary_dir:
        directory = Path(temporary_dir)
        log_path = directory / "live.jsonl"
        initial_records = [
            make_record("ERROR", f"{QUERY} initial-match", 0),
            make_record("INFO", f"{QUERY} initial-wrong-level", 1),
        ]
        log_path.write_text("\n".join(initial_records) + "\n", encoding="utf-8")
        environment = os.environ.copy()
        environment["LOGLOOM_BOOKMARKS"] = str(directory / "bookmarks.json")
        environment["LOGLOOM_SAVED_SEARCHES"] = str(directory / "saved-searches.json")
        server_log = directory / "server.log"
        with server_log.open("w", encoding="utf-8") as output:
            process = subprocess.Popen(
                [str(binary), "--follow", str(log_path), "--no-open"],
                cwd=directory,
                env=environment,
                stdout=output,
                stderr=subprocess.STDOUT,
                text=True,
            )
        try:
            url_pattern = re.compile(r"http://127\.0\.0\.1:\d+/")
            deadline = time.monotonic() + args.timeout
            base_url = None
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    break
                match = url_pattern.search(server_log.read_text(encoding="utf-8", errors="replace"))
                if match:
                    base_url = match.group(0).rstrip("/")
                    break
                time.sleep(0.1)
            if base_url is None:
                startup_output = server_log.read_text(encoding="utf-8", errors="replace")
                raise RuntimeError(f"Logloom failed to start:\n{startup_output}")
            check_browser(base_url, log_path, args.timeout)
        finally:
            stop_server(process)

    print("live filtered tail smoke check passed")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"live filtered tail smoke check failed: {error}", file=sys.stderr)
        raise SystemExit(1)
