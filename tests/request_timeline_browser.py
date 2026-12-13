#!/usr/bin/env python3
"""Exercise the request timeline through the local UI in Chromium."""

import argparse
import json
import os
import queue
import re
import subprocess
import sys
import threading
import time
import uuid
from pathlib import Path
from urllib.parse import urlsplit, urlunsplit
from urllib.request import Request, urlopen


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_BINARY", "target/release/logloom")),
        help="logloom binary to start when LOGLOOM_BASE_URL is unset",
    )
    parser.add_argument(
        "--log",
        type=Path,
        action="append",
        default=[],
        help="log file to load when starting a local server; may be repeated",
    )
    parser.add_argument(
        "--base-url",
        default=os.environ.get("LOGLOOM_BASE_URL"),
        help="reuse an already running server (or set LOGLOOM_BASE_URL)",
    )
    parser.add_argument(
        "--screenshot-dir",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_SCREENSHOT_DIR", ".browser-smoke")),
        help="directory for browser screenshots",
    )
    parser.add_argument("--timeout", type=float, default=20.0, help="browser wait timeout in seconds")
    return parser.parse_args()


def server_root(value):
    parsed = urlsplit(value)
    if parsed.scheme not in {"http", "https"} or not parsed.netloc:
        raise ValueError(f"invalid server URL: {value}")
    path = parsed.path.rstrip("/")
    return urlunsplit((parsed.scheme, parsed.netloc, path, "", ""))


def start_server(binary, logs, timeout):
    binary = binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError(f"logloom binary is missing or not executable: {binary}")
    for log in logs:
        if not log.is_file():
            raise FileNotFoundError(f"log file does not exist: {log}")

    process = subprocess.Popen(
        [str(binary), *(str(log.resolve()) for log in logs), "--no-open"],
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
                return process, server_root(match.group(0))
        except queue.Empty:
            if process.poll() is not None:
                break
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)
    raise RuntimeError("server did not start:\n" + "\n".join(startup_lines))


def import_log(base_url, name, lines):
    body = json.dumps({"name": name, "content": "\n".join(lines) + "\n"}).encode()
    request = Request(
        f"{base_url}/api/import",
        data=body,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urlopen(request, timeout=10) as response:
        result = json.loads(response.read().decode("utf-8"))
    if result.get("count") != len(lines):
        raise AssertionError(f"imported {result.get('count')} rows, expected {len(lines)}")
    return result["source"]


def seed_logs(base_url):
    request_id = f"browser-smoke-{uuid.uuid4().hex[:12]}"
    api_lines = [
        json.dumps(
            {
                "timestamp": "2026-12-12T10:00:01Z",
                "level": "INFO",
                "request_id": request_id,
                "msg": f"FIRST_EVENT_MARKER {request_id}",
            }
        ),
        json.dumps(
            {
                "timestamp": "2026-12-12T10:00:03Z",
                "level": "ERROR",
                "request_id": request_id,
                "msg": f"ERROR_RAW_MARKER {request_id}: original database failure text",
            }
        ),
        json.dumps(
            {
                "timestamp": "2026-12-12T10:00:04Z",
                "level": "INFO",
                "request_id": f"{request_id}0",
                "msg": f"NEAR_MATCH_MARKER {request_id}0",
            }
        ),
        json.dumps(
            {
                "level": "WARN",
                "request_id": request_id,
                "msg": f"UNDATED_EVENT_MARKER {request_id}",
            }
        ),
    ]
    worker_lines = [
        json.dumps(
            {
                "timestamp": "2026-12-12T10:00:02Z",
                "level": "WARN",
                "request_id": request_id,
                "msg": f"WORKER_EVENT_MARKER {request_id}",
            }
        )
    ]
    import_log(base_url, f"browser-smoke-api-{request_id}", api_lines)
    import_log(base_url, f"browser-smoke-worker-{request_id}", worker_lines)
    return request_id


def run_browser_checks(base_url, request_id, screenshot_dir, timeout):
    try:
        from playwright.sync_api import sync_playwright
    except ImportError as error:
        raise RuntimeError("Playwright is required; install the Python playwright package") from error

    screenshot_dir.mkdir(parents=True, exist_ok=True)
    console_errors = []
    page_errors = []
    server_errors = []
    page = None

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            page = browser.new_page(viewport={"width": 1440, "height": 1100})
            page.set_default_timeout(timeout * 1000)
            page.on("console", lambda message: console_errors.append(message.text) if message.type == "error" else None)
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on(
                "response",
                lambda response: server_errors.append(f"{response.status} {response.url}")
                if response.status >= 500
                else None,
            )
            page.route("**/favicon.ico", lambda route: route.fulfill(status=204, body=""))
            page.goto(base_url, wait_until="networkidle", timeout=timeout * 1000)
            page.locator("#request-trail-tools > summary").click()
            page.locator("#request-trail-id").fill(request_id)
            page.get_by_role("button", name="查询轨迹").click()

            status = page.locator("#request-trail-status")
            status.wait_for(
                state="visible",
                timeout=timeout * 1000,
            )
            page.get_by_text(f"编号 {request_id}：找到 4 条日志事件", exact=True).wait_for(
                timeout=timeout * 1000
            )

            all_events = page.locator(".request-trail-event")
            timed_events = page.locator(".request-trail-event:not(.undated)")
            undated_events = page.locator(".request-trail-event.undated")
            if all_events.count() != 4 or timed_events.count() != 3 or undated_events.count() != 1:
                raise AssertionError(
                    f"unexpected timeline event counts: all={all_events.count()}, "
                    f"dated={timed_events.count()}, undated={undated_events.count()}"
                )

            timed_cards = timed_events.all()
            timed_raw = [card.locator(".request-trail-raw").inner_text() for card in timed_cards]
            expected_markers = ["FIRST_EVENT_MARKER", "WORKER_EVENT_MARKER", "ERROR_RAW_MARKER"]
            if [next((marker for marker in expected_markers if marker in raw), None) for raw in timed_raw] != expected_markers:
                raise AssertionError(f"timeline is not chronologically ordered: {timed_raw}")
            if any("NEAR_MATCH_MARKER" in card.locator(".request-trail-raw").inner_text() for card in all_events.all()):
                raise AssertionError("prefix-like request ID was incorrectly included in the timeline")

            intervals = [card.locator(".request-trail-interval").inner_text() for card in timed_cards]
            if intervals[0] != "首条可识别时间" or intervals[1:] != ["距上一事件 1.000 秒"] * 2:
                raise AssertionError(f"unexpected event intervals: {intervals}")
            undated = undated_events.first
            if "UNDATED_EVENT_MARKER" not in undated.locator(".request-trail-raw").inner_text():
                raise AssertionError("the event without a timestamp was not retained")
            if "不参与时间排序" not in undated.locator(".request-trail-interval").inner_text():
                raise AssertionError("the undated event is not marked as excluded from time ordering")

            error_card = next(
                card for card in timed_cards if "ERROR_RAW_MARKER" in card.locator(".request-trail-raw").inner_text()
            )
            error_raw = error_card.locator(".request-trail-raw").inner_text()
            if "original database failure text" not in error_raw:
                raise AssertionError(f"ERROR event did not preserve its original raw line: {error_raw}")
            page.screenshot(path=str(screenshot_dir / "request-timeline.png"), full_page=True)

            error_card.get_by_role("button", name="查看原日志上下文").click()
            page.get_by_text("已定位到原始日志行，并载入前后上下文。", exact=True).wait_for(
                timeout=timeout * 1000
            )
            context = page.locator("#results-list .log-card .context-content").first
            context.get_by_text("ERROR_RAW_MARKER", exact=False).wait_for(timeout=timeout * 1000)
            context_text = context.inner_text()
            for marker in ["FIRST_EVENT_MARKER", "ERROR_RAW_MARKER", "NEAR_MATCH_MARKER"]:
                if marker not in context_text:
                    raise AssertionError(f"context jump omitted neighboring raw line {marker}: {context_text}")
            page.screenshot(path=str(screenshot_dir / "request-timeline-context.png"), full_page=True)

            missing_id = f"browser-smoke-missing-{uuid.uuid4().hex[:12]}"
            page.locator("#request-trail-id").fill(missing_id)
            page.get_by_role("button", name="查询轨迹").click()
            page.get_by_text(f"编号 {missing_id}：没有找到匹配日志", exact=True).wait_for(
                timeout=timeout * 1000
            )
            if page.locator(".request-trail-event").count() != 0:
                raise AssertionError("empty query left stale timeline events on screen")
            if not page.locator("#request-trail-export").is_hidden():
                raise AssertionError("empty query left the stale export button visible")

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    "browser errors detected: "
                    f"console={console_errors}, page={page_errors}, HTTP 5xx={server_errors}"
                )
        except Exception:
            if page is not None:
                try:
                    page.screenshot(path=str(screenshot_dir / "request-timeline-failure.png"), full_page=True)
                except Exception:
                    pass
            raise
        finally:
            browser.close()


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def main():
    args = parse_args()
    process = None
    try:
        if args.base_url:
            base_url = server_root(args.base_url)
        else:
            process, base_url = start_server(args.binary, args.log, args.timeout)
        request_id = seed_logs(base_url)
        run_browser_checks(base_url, request_id, args.screenshot_dir, args.timeout)
    except Exception as error:
        print(f"Browser smoke failed: {error}", file=sys.stderr)
        return 1
    finally:
        stop_server(process)
    print("Browser smoke passed: request timeline sorting, intervals, exact IDs, undated events, raw context, and empty re-query.")
    print(f"Screenshots: {args.screenshot_dir.resolve()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
