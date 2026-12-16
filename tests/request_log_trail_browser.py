#!/usr/bin/env python3
"""Verify request-log context navigation in a real Chromium browser."""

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
LOGS = [Path("examples/request_log_trail") / name for name in ("api.jsonl", "worker.jsonl")]
REQUEST_ID = "req-demo-20261216-17"
TRACE_ID = "trace-demo-20261216-9f31"
UNDATED_ID = "req-demo-undated-42"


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
        default=Path("examples/request_log_trail/screenshots"),
        help="directory for desensitized browser screenshots",
    )
    parser.add_argument("--timeout", type=float, default=20.0, help="browser wait timeout in seconds")
    return parser.parse_args()


def start_server(binary, timeout):
    binary = binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError(f"logloom binary is missing or not executable: {binary}")
    for log in LOGS:
        if not (ROOT / log).is_file():
            raise FileNotFoundError(f"fixture does not exist: {ROOT / log}")

    process = subprocess.Popen(
        [str(binary), *(str(log) for log in LOGS), "--no-open"],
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
                base_url = urlunsplit((parsed.scheme, parsed.netloc, parsed.path.rstrip("/"), "", ""))
                return process, base_url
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


def expected_rows(paths, locations):
    rows = []
    for path, line_number in locations:
        raw = (ROOT / path).read_text(encoding="utf-8").splitlines()[line_number - 1]
        rows.append((path.as_posix(), line_number, raw))
    return rows


def assert_context(page, kind, identifier, rows, order_description):
    from playwright.sync_api import expect

    context = page.get_by_test_id("request-context-view")
    expect(context.locator("h2")).to_have_text(f"{kind}={identifier}")
    expect(context.locator(".request-context-heading p")).to_contain_text(order_description)
    expect(context.locator(".request-context-heading p")).to_contain_text(f"找到 {len(rows)} 条匹配记录")
    entries = context.get_by_test_id("request-context-entry")
    expect(entries).to_have_count(len(rows))
    expect(entries.locator(".request-context-location")).to_have_text(
        [f"{source} · 第 {line_number} 行" for source, line_number, _ in rows]
    )
    expect(entries.locator(".request-context-raw")).to_have_text([raw for _, _, raw in rows])


def open_context(page, card, kind, identifier, rows, order_description, screenshot_path=None):
    from playwright.sync_api import expect

    link = card.locator(
        f'[data-testid="request-context-link"][data-request-context-kind="{kind}"]'
        f'[data-request-context-id="{identifier}"]'
    )
    expect(link).to_be_visible()
    link.click()
    assert_context(page, kind, identifier, rows, order_description)
    if screenshot_path:
        page.get_by_test_id("request-context-view").screenshot(path=screenshot_path)


def return_to_hit(page, card, original_scroll_y):
    from playwright.sync_api import expect

    page.get_by_test_id("request-context-return").click()
    expect(page.get_by_test_id("request-context-view")).to_be_hidden()
    expect(card).to_be_visible()
    expect(card.locator(".log-message")).to_contain_text("REQUEST_CONTEXT_ANCHOR")
    restored_scroll_y = page.evaluate("window.scrollY")
    if abs(restored_scroll_y - original_scroll_y) > 1:
        raise AssertionError(
            f"return did not restore the original hit position: {restored_scroll_y} != {original_scroll_y}"
        )


def run_browser_smoke(base_url, screenshot_dir, timeout):
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("Playwright is required; install the Python playwright package") from error

    screenshot_dir.mkdir(parents=True, exist_ok=True)
    console_errors = []
    page_errors = []
    server_errors = []

    request_rows = expected_rows(LOGS, [(LOGS[0], 2), (LOGS[1], 1), (LOGS[1], 2), (LOGS[0], 1), (LOGS[0], 5), (LOGS[1], 3)])
    trace_rows = expected_rows(LOGS, [(LOGS[1], 5), (LOGS[0], 6), (LOGS[0], 1), (LOGS[0], 5), (LOGS[1], 6)])
    undated_rows = expected_rows(LOGS, [(LOGS[0], 7), (LOGS[1], 7)])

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
            expect(page.locator("#source-list li")).to_have_count(2)

            query = page.locator("#query-input")
            query.fill("REQUEST_CONTEXT_ANCHOR")
            card = page.locator("#results-list .log-card").filter(has_text="REQUEST_CONTEXT_ANCHOR").first
            expect(card).to_be_visible()
            expect(page.locator("#results-list .log-card")).to_have_count(1)
            card.locator(".expand-hint").click()
            expect(card.locator(".log-row")).to_have_attribute("aria-expanded", "true")
            expect(card.locator(".log-details")).to_be_visible()
            expect(card.locator('.request-trail-link[data-request-trail-kind="request_id"]')).to_contain_text(
                f"request_id={REQUEST_ID}"
            )
            expect(card.locator('.request-trail-link[data-request-trail-kind="trace_id"]')).to_contain_text(
                f"trace_id={TRACE_ID}"
            )
            card.evaluate(
                "element => window.scrollTo(0, Math.max(0, element.getBoundingClientRect().top + window.scrollY - 220))"
            )
            original_scroll_y = page.evaluate("window.scrollY")

            open_context(
                page,
                card,
                "request_id",
                REQUEST_ID,
                request_rows,
                "按日志时间排序；同一时间按来源和行号排列，无时间记录置后",
                screenshot_dir / "request-id-context.png",
            )
            context_raw = page.get_by_test_id("request-context-view").locator(".request-context-raw").all_text_contents()
            if any("NEAR_MATCH_MUST_NOT_APPEAR" in raw or "TEXT_ONLY_MARKER" in raw for raw in context_raw):
                raise AssertionError("near-match or ordinary-text record was incorrectly associated with request_id")
            return_to_hit(page, card, original_scroll_y)

            open_context(
                page,
                card,
                "trace_id",
                TRACE_ID,
                trace_rows,
                "按日志时间排序；同一时间按来源和行号排列，无时间记录置后",
                screenshot_dir / "trace-id-context.png",
            )
            trace_raw = page.get_by_test_id("request-context-view").locator(".request-context-raw").all_text_contents()
            if any("NEAR_MATCH_MUST_NOT_APPEAR" in raw or "WORKER_REQUEST_STARTED" in raw for raw in trace_raw):
                raise AssertionError("near-match or request_id-only record was incorrectly associated with trace_id")
            return_to_hit(page, card, original_scroll_y)
            card.screenshot(path=screenshot_dir / "returned-search-hit.png")

            query.fill("UNDATED_ONLY_ANCHOR")
            undated_card = page.locator("#results-list .log-card").filter(has_text="UNDATED_ONLY_ANCHOR").first
            expect(undated_card).to_be_visible()
            undated_link = undated_card.locator(
                f'[data-testid="request-context-link"][data-request-context-id="{UNDATED_ID}"]'
            )
            undated_link.click()
            assert_context(page, "request_id", UNDATED_ID, undated_rows, "按日志来源和原始行号排序")
            page.get_by_test_id("request-context-view").screenshot(path=screenshot_dir / "undated-context.png")

            query.fill("TEXT_ONLY_MARKER")
            text_only_card = page.locator("#results-list .log-card").filter(has_text="TEXT_ONLY_MARKER").first
            expect(text_only_card).to_be_visible()
            text_only_card.locator(".expand-hint").click()
            expect(text_only_card.locator(".log-row")).to_have_attribute("aria-expanded", "true")
            expect(text_only_card.locator(".log-details")).to_be_visible()
            expect(text_only_card.locator("[data-testid=" + '"request-context-link"]')).to_have_count(0)
            expect(text_only_card.locator(".request-trail-link")).to_have_count(0)
            text_only_card.screenshot(path=screenshot_dir / "ordinary-text-only.png")

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    "browser errors detected: "
                    f"console={console_errors}, page={page_errors}, HTTP 5xx={server_errors}"
                )
        except Exception:
            try:
                page.screenshot(path=screenshot_dir / "request-log-trail-failure.png", full_page=True)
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
        print(f"Request log trail browser smoke failed: {error}", file=sys.stderr)
        return 1
    finally:
        stop_server(process)
    print("真实 Chromium 验证通过：request_id/trace_id 精确跨文件关联、排序、原文和返回命中位置。")
    print("覆盖无时间排序说明、相似编号排除及普通文本不自动关联。")
    print(f"脱敏截图：{args.screenshot_dir.resolve()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
