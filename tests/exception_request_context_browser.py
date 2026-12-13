#!/usr/bin/env python3
"""Smoke-test exception filtering, stack expansion, and request-context jumps."""

import argparse
import os
import queue
import re
import subprocess
import sys
import threading
import time
from pathlib import Path
from urllib.parse import urlsplit, urlunsplit

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = Path("tests/fixtures/exception_request_context.log")
REQUEST_ID = "browser-smoke-42"
SUMMARY = "ValueError: browser smoke failure"


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_BINARY", "target/release/logloom")),
        help="logloom binary to start",
    )
    parser.add_argument(
        "--screenshot-dir",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_SCREENSHOT_DIR", ".browser-smoke")),
        help="directory for the three browser screenshots",
    )
    parser.add_argument("--timeout", type=float, default=20.0, help="browser wait timeout in seconds")
    return parser.parse_args()


def start_server(binary, timeout):
    binary = binary.resolve()
    fixture = ROOT / FIXTURE
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError(f"logloom binary is missing or not executable: {binary}")
    if not fixture.is_file():
        raise FileNotFoundError(f"browser fixture does not exist: {fixture}")

    process = subprocess.Popen(
        [str(binary), str(FIXTURE), "--no-open"],
        cwd=ROOT,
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
                return process, urlunsplit((parsed.scheme, parsed.netloc, parsed.path.rstrip("/"), "", ""))
        except queue.Empty:
            if process.poll() is not None:
                break
    stop_server(process)
    raise RuntimeError("server did not start:\n" + "\n".join(startup_lines))


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def run_browser_smoke(base_url, screenshot_dir, timeout):
    try:
        from playwright.sync_api import expect, sync_playwright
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

            summary_chip = page.locator(f'[data-exception-summary="{SUMMARY}"]')
            expect(summary_chip).to_be_visible()
            expect(summary_chip).to_contain_text("1 次")
            summary_chip.click()

            filtered_events = page.locator("#results-list .event-card")
            expect(filtered_events).to_have_count(1)
            expect(page.locator("#results-list")).not_to_contain_text("RuntimeError: unrelated browser smoke failure")
            expect(page.locator(f'[data-exception-summary="{SUMMARY}"]')).to_have_attribute("aria-pressed", "true")
            page.locator("#results-section").screenshot(path=screenshot_dir / "exception-summary-filter.png")

            event_card = filtered_events.first
            event_card.locator(".log-row").click()
            expect(event_card.locator(".log-row")).to_have_attribute("aria-expanded", "true")
            expect(event_card.locator(".event-stack-raw")).to_contain_text('raise ValueError("browser smoke failure")')
            expect(event_card.locator(".event-stack-raw").last).to_have_text(SUMMARY)
            expect(event_card.locator(".event-context-before")).to_contain_text("REQUEST_CONTEXT_MARKER")
            page.locator("#results-list .event-card").first.screenshot(path=screenshot_dir / "exception-stack-expanded.png")

            page.locator("#request-trail-tools > summary").click()
            page.locator("#request-trail-id").fill(REQUEST_ID)
            page.get_by_role("button", name="查询轨迹", exact=True).click()
            trail_events = page.locator(".request-trail-event")
            expect(page.locator("#request-trail-status")).to_have_text(f"编号 {REQUEST_ID}：找到 3 条日志事件")
            expect(trail_events.locator(".request-trail-raw")).to_contain_text(
                ["REQUEST_BEFORE_STACK", "REQUEST_CONTEXT_MARKER", "REQUEST_AFTER_STACK"]
            )
            trail_events.first.get_by_role("button", name="查看原日志上下文").click()

            expect(page.locator("#request-trail-status")).to_have_text("已定位到原始日志行，并载入前后上下文。")
            context_card = page.locator("#results-list .log-card").first
            context = context_card.locator(".context-content")
            expect(context).to_contain_text("REQUEST_BEFORE_STACK")
            expect(context).to_contain_text("Traceback (most recent call last):")
            expect(context).to_contain_text(SUMMARY)
            expect(context_card.locator(".context-line.current .context-number")).to_have_text("1")
            context_card.screenshot(path=screenshot_dir / "request-context-jump.png")

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    "browser errors detected: "
                    f"console={console_errors}, page={page_errors}, HTTP 5xx={server_errors}"
                )
        except Exception:
            if page is not None:
                try:
                    page.screenshot(path=screenshot_dir / "exception-context-failure.png", full_page=True)
                except Exception:
                    pass
            raise
        finally:
            browser.close()


def main():
    args = parse_args()
    process = None
    try:
        process, base_url = start_server(args.binary, args.timeout)
        run_browser_smoke(base_url, args.screenshot_dir, args.timeout)
    except Exception as error:
        print(f"Exception context browser smoke failed: {error}", file=sys.stderr)
        return 1
    finally:
        stop_server(process)
    print("Browser smoke passed: exception filtering, stack expansion, and request-context jump.")
    print(f"Screenshots: {args.screenshot_dir.resolve()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
