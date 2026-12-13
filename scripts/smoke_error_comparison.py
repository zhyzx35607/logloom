#!/usr/bin/env python3
"""Smoke-test the error comparison workflow in the bundled Chromium browser."""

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
LOG_DIRECTORY = ROOT / "examples" / "error-comparison"
LOG_EXTENSIONS = {".json", ".jsonl", ".log", ".txt"}


def parse_args():
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    binary_name = "logloom.exe" if os.name == "nt" else "logloom"
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_BINARY", target_dir / "debug" / binary_name)),
        help="logloom binary to run; built with cargo build --locked if missing",
    )
    parser.add_argument("--baseline-log", type=Path, help="baseline log (defaults to the bundled pair)")
    parser.add_argument("--candidate-log", type=Path, help="candidate log (defaults to the bundled pair)")
    parser.add_argument(
        "--screenshot",
        type=Path,
        default=ROOT / ".browser-smoke" / "error-comparison.png",
        help="where to save the successful full-page screenshot",
    )
    parser.add_argument("--timeout", type=float, default=30.0, help="browser wait timeout in seconds")
    return parser.parse_args()


def resolve_path(path):
    return path if path.is_absolute() else ROOT / path


def comparison_logs(args):
    if bool(args.baseline_log) != bool(args.candidate_log):
        raise ValueError("--baseline-log and --candidate-log must be provided together")
    if args.baseline_log:
        logs = [resolve_path(args.baseline_log), resolve_path(args.candidate_log)]
    else:
        if not LOG_DIRECTORY.is_dir():
            raise FileNotFoundError(f"example log directory does not exist: {LOG_DIRECTORY}")
        logs = sorted(
            (path for path in LOG_DIRECTORY.iterdir() if path.is_file() and path.suffix.lower() in LOG_EXTENSIONS),
            key=log_order,
        )
        if len(logs) != 2:
            raise ValueError(f"expected exactly two example logs in {LOG_DIRECTORY}, found {len(logs)}")
    missing = [path for path in logs if not path.is_file()]
    if missing:
        raise FileNotFoundError("log file does not exist: " + ", ".join(str(path) for path in missing))
    return logs


def log_order(path):
    name = path.stem.lower()
    baseline_terms = ("baseline", "before", "previous", "old", "left", "original", "v1")
    candidate_terms = ("candidate", "after", "current", "new", "right", "v2")
    if any(term in name for term in baseline_terms):
        role = 0
    elif any(term in name for term in candidate_terms):
        role = 1
    else:
        role = 0
    return role, name


def ensure_binary(binary):
    binary = resolve_path(binary).resolve()
    if not binary.is_file():
        print(f"Building {binary} with cargo build --locked", flush=True)
        subprocess.run(["cargo", "build", "--locked"], cwd=ROOT, check=True)
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError(f"logloom binary is missing or not executable: {binary}")
    return binary


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def start_server(binary, seed_log, timeout):
    process = subprocess.Popen(
        [str(binary), str(seed_log), "--no-open"],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
    )
    output = queue.Queue()

    def collect_output():
        if process.stdout is not None:
            for line in process.stdout:
                output.put(line.rstrip())

    threading.Thread(target=collect_output, daemon=True).start()
    startup_lines = []
    deadline = time.monotonic() + timeout
    try:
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
        raise RuntimeError("server did not start:\n" + "\n".join(startup_lines))
    except BaseException:
        stop_server(process)
        raise


def entry_raw(entry):
    return entry.get("raw") or entry.get("message") or ""


def require_group(groups, kind, message, left_count, right_count, delta, level="ERROR"):
    matches = [
        (index, group)
        for index, group in groups
        if group.get("kind") == kind
        and group.get("message") == message
        and str(group.get("level", "")).upper() == level
    ]
    if len(matches) != 1:
        raise AssertionError(f"expected one {level} {kind} group for {message!r}; found {len(matches)}")
    index, group = matches[0]
    expected = {"left_count": left_count, "right_count": right_count, "delta": delta}
    differences = {
        field: (group.get(field), expected_value)
        for field, expected_value in expected.items()
        if group.get(field) != expected_value
    }
    if differences:
        raise AssertionError(f"unexpected counts for {level} {kind} group {message!r}: {differences}")
    return index, group


def assert_group_entries(group, left_messages, right_messages):
    for side, expected in (("left", left_messages), ("right", right_messages)):
        entries = group.get(f"{side}_entries", [])
        actual = [entry.get("message") for entry in entries]
        if actual != expected:
            raise AssertionError(f"unexpected {side} original messages: expected {expected!r}, found {actual!r}")
        if any(expected_message not in entry_raw(entry) for entry, expected_message in zip(entries, expected)):
            raise AssertionError(f"{side} original log line does not contain its expected message")


def assert_group_counts(card, left_count, right_count, delta):
    counts = card.locator(".diff-group-counts")
    delta_label = f"+{delta}" if delta > 0 else str(delta)
    from playwright.sync_api import expect

    expect(counts).to_contain_text(f"基准 {left_count} 条")
    expect(counts).to_contain_text(f"对比 {right_count} 条")
    expect(counts).to_contain_text(f"变化 {delta_label} 条")


def assert_card_entries(page, group_index, group):
    from playwright.sync_api import expect

    card = page.locator(f'#compare-results .diff-card[data-index="{group_index}"]')
    expect(card).to_be_visible()
    trigger = card.locator(".diff-trigger")
    trigger.click()
    expect(card.locator(".diff-trigger")).to_have_attribute("aria-expanded", "true")

    sides = card.locator(".diff-context-side")
    expect(sides).to_have_count(2)
    for side_index, entries_key in enumerate(("left_entries", "right_entries")):
        side = sides.nth(side_index)
        expected_entries = group.get(entries_key, [])
        raw_entries = side.locator(".diff-raw-entry pre")
        if expected_entries:
            expect(raw_entries).to_have_text([entry_raw(entry) for entry in expected_entries])
            expect(side.locator(".diff-raw-empty")).to_have_count(0)
        else:
            expect(side.locator(".diff-raw-empty")).to_have_text("此侧没有对应日志")
            expect(raw_entries).to_have_count(0)
    return card


def run_browser(base_url, logs, screenshot_path, timeout):
    os.environ.setdefault("PLAYWRIGHT_BROWSERS_PATH", str(Path.home() / ".cache" / "ms-playwright"))
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("Python Playwright is required; install the repository's browser-test dependencies") from error

    screenshot_path = resolve_path(screenshot_path)
    screenshot_path.parent.mkdir(parents=True, exist_ok=True)
    timeout_ms = int(timeout * 1000)
    console_errors = []
    page_errors = []
    server_errors = []
    failed_screenshot = screenshot_path.with_name(f"{screenshot_path.stem}-failed{screenshot_path.suffix}")

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)
        page = browser.new_page(viewport={"width": 1440, "height": 1000}, device_scale_factor=1)
        page.set_default_timeout(timeout_ms)
        page.on("console", lambda message: console_errors.append(message.text) if message.type == "error" else None)
        page.on("pageerror", lambda error: page_errors.append(str(error)))
        page.on("response", lambda response: server_errors.append(f"{response.status} {response.url}") if response.status >= 500 else None)
        try:
            page.goto(base_url, wait_until="networkidle", timeout=timeout_ms)
            page.locator("#compare-nav").click()
            expect(page.locator("#compare-view")).to_be_visible()

            status = page.locator("#compare-status")
            for selector, log_path in zip(("#compare-baseline-file", "#compare-candidate-file"), logs):
                page.locator(selector).set_input_files(str(log_path))
                expect(status).to_contain_text("已导入")
                select_selector = "#compare-baseline" if selector == "#compare-baseline-file" else "#compare-candidate"
                expect(page.locator(select_selector)).to_have_value(log_path.name)

            expect(page.locator("#compare-baseline")).not_to_have_value("")
            expect(page.locator("#compare-candidate")).not_to_have_value("")
            page.locator("#compare-mode").select_option("errors")
            with page.expect_response(lambda response: "/api/compare?" in response.url, timeout=timeout_ms) as response_info:
                page.locator("#compare-run").click()
            response = response_info.value
            if response.status != 200:
                raise AssertionError(f"compare API returned HTTP {response.status}: {response.text()}")
            comparison = response.json()
            expect(status).to_contain_text("对比完成")

            if (
                comparison.get("complete") is not True
                or comparison.get("comparison_basis") != "occurrence_count"
                or comparison.get("comparison_mode") != "errors"
            ):
                raise AssertionError(f"comparison response is incomplete or uses an unexpected basis: {comparison}")
            error_groups = [
                (index, group)
                for index, group in enumerate(comparison.get("groups", []))
                if str(group.get("level", "")).upper() == "ERROR"
            ]
            increased_index, increased_group = require_group(
                error_groups, "increased", "数据库连接池耗尽", 2, 5, 3
            )
            assert_group_entries(
                increased_group,
                ["数据库连接池耗尽", "数据库连接池耗尽"],
                ["数据库连接池耗尽"] * 5,
            )
            increased_card = assert_card_entries(page, increased_index, increased_group)
            assert_group_counts(increased_card, 2, 5, 3)

            baseline_entry = increased_group["left_entries"][0]
            baseline_raw = increased_card.locator(".diff-context-side").nth(0).locator(".diff-raw-entry").first
            baseline_raw.locator("button", has_text="在日志中查看").scroll_into_view_if_needed()
            comparison_scroll = page.evaluate("window.scrollY")
            baseline_raw.locator("button", has_text="在日志中查看").click()
            original_card = page.locator("#results-list .log-card").first
            expect(original_card).to_be_visible()
            expect(original_card.locator(".log-message")).to_contain_text(
                baseline_entry.get("message") or baseline_entry.get("raw") or ""
            )
            expect(original_card.locator(".log-source")).to_contain_text(logs[0].name)
            expect(page.locator("#compare-return-button")).to_be_visible()
            page.locator("#compare-return-button").click()
            expect(page.locator("#compare-view")).to_be_visible()
            expect(increased_card).to_be_visible()
            expect(increased_card.locator(".diff-trigger")).to_have_attribute("aria-expanded", "true")
            page.wait_for_function(
                "scroll => Math.abs(window.scrollY - scroll) <= 2",
                arg=comparison_scroll,
                timeout=timeout_ms,
            )

            candidate_entry = increased_group["right_entries"][0]
            candidate_raw = increased_card.locator(".diff-context-side").nth(1).locator(".diff-raw-entry").first
            candidate_raw.locator("button", has_text="在日志中查看").scroll_into_view_if_needed()
            comparison_scroll = page.evaluate("window.scrollY")
            candidate_raw.locator("button", has_text="在日志中查看").click()
            original_card = page.locator("#results-list .log-card").first
            expect(original_card).to_be_visible()
            expect(original_card.locator(".log-message")).to_contain_text(
                candidate_entry.get("message") or candidate_entry.get("raw") or ""
            )
            expect(original_card.locator(".log-source")).to_contain_text(logs[1].name)
            expect(page.locator("#compare-return-button")).to_be_visible()
            page.locator("#compare-return-button").click()
            expect(page.locator("#compare-view")).to_be_visible()
            expect(increased_card).to_be_visible()
            expect(increased_card.locator(".diff-trigger")).to_have_attribute("aria-expanded", "true")
            page.wait_for_function(
                "scroll => Math.abs(window.scrollY - scroll) <= 2",
                arg=comparison_scroll,
                timeout=timeout_ms,
            )

            added_index, added_group = require_group(
                error_groups, "added", "任务队列容量不足", 0, 1, 1
            )
            assert_group_entries(added_group, [], ["任务队列容量不足"])
            added_card = assert_card_entries(page, added_index, added_group)
            assert_group_counts(added_card, 0, 1, 1)

            removed_index, removed_group = require_group(
                error_groups, "removed", "旧版签名校验失败", 1, 0, -1
            )
            assert_group_entries(removed_group, ["旧版签名校验失败"], [])
            removed_card = assert_card_entries(page, removed_index, removed_group)
            assert_group_counts(removed_card, 1, 0, -1)

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    "browser reported errors:\n"
                    + "\n".join(
                        [*(f"console: {item}" for item in console_errors),
                         *(f"page: {item}" for item in page_errors),
                         *(f"server: {item}" for item in server_errors)]
                    )
                )
            page.screenshot(path=str(screenshot_path), full_page=True)
            print(f"Error comparison smoke passed; screenshot: {screenshot_path}")
        except BaseException:
            try:
                page.screenshot(path=str(failed_screenshot), full_page=True)
                print(f"Failure screenshot: {failed_screenshot}", file=sys.stderr)
            except Exception:
                pass
            raise
        finally:
            browser.close()


def main():
    args = parse_args()
    if args.timeout <= 0:
        raise ValueError("--timeout must be greater than zero")
    logs = comparison_logs(args)
    binary = ensure_binary(args.binary)
    with tempfile.TemporaryDirectory(prefix="logloom-smoke-") as temporary_directory:
        seed_log = Path(temporary_directory) / "seed.log"
        seed_log.touch()
        process = None
        try:
            process, base_url = start_server(binary, seed_log, args.timeout)
            print(f"Using baseline {logs[0].name} and candidate {logs[1].name}", flush=True)
            run_browser(base_url, logs, args.screenshot, args.timeout)
        finally:
            stop_server(process)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except KeyboardInterrupt:
        raise SystemExit(130)
    except Exception as error:
        print(f"Error comparison smoke failed: {error}", file=sys.stderr)
        raise SystemExit(1)
