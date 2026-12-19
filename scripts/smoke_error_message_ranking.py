#!/usr/bin/env python3
"""Exercise error-message ranking API and UI with temporary JSONL logs."""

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
MESSAGES = (
    "Order 41 failed",
    "Database unavailable",
    "Order 42 failed",
)
API_RECORDS = (
    ("INFO", "API service started"),
    ("ERROR", MESSAGES[0]),
    ("INFO", "retrying order 41"),
    ("ERROR", MESSAGES[1]),
    ("ERROR", MESSAGES[2]),
    ("ERROR", MESSAGES[0]),
    ("INFO", "API service ready"),
)
WORKER_RECORDS = (
    ("INFO", "worker started"),
    ("ERROR", MESSAGES[0]),
    ("ERROR", MESSAGES[1]),
    ("ERROR", MESSAGES[2]),
)
ALL_EXPECTED = [
    (MESSAGES[0], 3, [("api.jsonl", 2), ("api.jsonl", 6), ("worker.jsonl", 2)]),
    (MESSAGES[1], 2, [("api.jsonl", 4), ("worker.jsonl", 3)]),
    (MESSAGES[2], 2, [("api.jsonl", 5), ("worker.jsonl", 4)]),
]
API_EXPECTED = [
    (MESSAGES[0], 2, [("api.jsonl", 2), ("api.jsonl", 6)]),
    (MESSAGES[1], 1, [("api.jsonl", 4)]),
    (MESSAGES[2], 1, [("api.jsonl", 5)]),
]


def assert_equal(actual, expected, description):
    if actual != expected:
        raise AssertionError(f"{description}: expected {expected!r}, got {actual!r}")


def fixture_lines(records):
    return [
        json.dumps(
            {
                "timestamp": f"2026-12-19T10:00:{index:02d}Z",
                "level": level,
                "message": message,
            },
            ensure_ascii=False,
            separators=(",", ":"),
        )
        for index, (level, message) in enumerate(records)
    ]


def write_fixtures(directory):
    expected_raw = {}
    for filename, records in (("api.jsonl", API_RECORDS), ("worker.jsonl", WORKER_RECORDS)):
        lines = fixture_lines(records)
        (directory / filename).write_text("\n".join(lines) + "\n", encoding="utf-8")
        expected_raw[filename] = lines
    return expected_raw


def fetch_json(base_url, source=None):
    query = urlencode({"source": source} if source else {})
    url = f"{base_url}/api/error-message-rankings"
    if query:
        url = f"{url}?{query}"
    with urlopen(url, timeout=10) as response:
        if response.status != 200:
            raise AssertionError(f"{url} returned HTTP {response.status}")
        return json.loads(response.read().decode("utf-8"))


def assert_report(report, expected, expected_total_entries, expected_raw, description):
    assert_equal(report.get("total"), len(expected), f"{description} total rankings")
    assert_equal(report.get("total_entries"), expected_total_entries, f"{description} total entries")
    actual = []
    for ranking in report.get("rankings", []):
        entries = ranking.get("entries", [])
        actual.append(
            (
                ranking.get("message"),
                ranking.get("count"),
                [
                    (
                        entry.get("source"),
                        entry.get("line_number"),
                        entry.get("raw"),
                    )
                    for entry in entries
                ],
            )
        )
    normalized_expected = [
        (
            message,
            count,
            [(source, line, expected_raw[source][line - 1]) for source, line in locations],
        )
        for message, count, locations in expected
    ]
    assert_equal(actual, normalized_expected, f"{description} ranking details and original rows")


def start_server(binary, fixture_dir, server_log, timeout):
    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(fixture_dir / "bookmarks.json")
    environment["LOGLOOM_SAVED_SEARCHES"] = str(fixture_dir / "saved-searches.json")
    with server_log.open("w", encoding="utf-8") as output:
        process = subprocess.Popen(
            [str(binary), "api.jsonl", "worker.jsonl", "--no-open"],
            cwd=fixture_dir,
            env=environment,
            stdout=output,
            stderr=subprocess.STDOUT,
            text=True,
        )

    url_pattern = re.compile(r"http://127\.0\.0\.1:\d+/?")
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        output = server_log.read_text(encoding="utf-8", errors="replace")
        match = url_pattern.search(output)
        if match:
            return process, match.group(0).rstrip("/")
        if process.poll() is not None:
            raise RuntimeError(f"Logloom exited during startup:\n{output}")
        time.sleep(0.1)
    output = server_log.read_text(encoding="utf-8", errors="replace")
    stop_server(process)
    raise TimeoutError(f"Timed out waiting for Logloom to start:\n{output}")


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=5)


def read_rankings(page):
    cards = page.locator("#error-message-ranking-list .error-message-ranking-card")
    rankings = []
    for card in cards.all():
        toggle = card.locator(".error-message-ranking-toggle")
        count = card.locator(".exception-summary-count").inner_text()
        rankings.append((toggle.get_attribute("data-error-message-ranking-toggle"), int(re.sub(r"\D", "", count))))
    return rankings


def wait_for_rankings(page, expected):
    page.wait_for_function(
        "expected => {"
        " const cards = [...document.querySelectorAll('#error-message-ranking-list .error-message-ranking-card')];"
        " return cards.length === expected.length && expected.every(([message, count], index) => {"
        "  const card = cards[index];"
        "  const button = card.querySelector('.error-message-ranking-toggle');"
        "  const countNode = card.querySelector('.exception-summary-count');"
        "  return button?.dataset.errorMessageRankingToggle === message && countNode &&"
        "   Number(countNode.textContent.replace(/\\D/g, '')) === count;"
        " });"
        "}",
        arg=expected,
        timeout=10_000,
    )


def run_browser(base_url, expected_raw, timeout):
    try:
        from playwright.sync_api import sync_playwright
    except ImportError as error:
        raise RuntimeError(
            "Playwright for Python is required; install it with `python3 -m pip install playwright`."
        ) from error

    console_errors = []
    page_errors = []
    http_errors = []
    timeout_ms = int(timeout * 1000)
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            context = browser.new_context(timezone_id="UTC", viewport={"width": 1440, "height": 1000})
            page = context.new_page()
            page.set_default_timeout(timeout_ms)
            page.on("console", lambda message: console_errors.append(message.text) if message.type == "error" else None)
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on(
                "response",
                lambda response: http_errors.append(f"{response.status} {response.url}")
                if response.status >= 500
                else None,
            )
            page.goto(base_url, wait_until="domcontentloaded", timeout=timeout_ms)
            page.wait_for_function(
                "[...document.querySelectorAll('#source-filter option')]"
                ".some(option => option.value === 'api.jsonl')",
                timeout=timeout_ms,
            )

            expected_all_ui = [(message, count) for message, count, _ in ALL_EXPECTED]
            wait_for_rankings(page, expected_all_ui)
            assert_equal(read_rankings(page), expected_all_ui, "all-source browser rankings")
            assert_equal(
                page.locator("#error-message-ranking-status").inner_text(),
                "命中 3 条完整消息、7 条错误日志",
                "all-source ranking status",
            )

            first_card = page.locator("#error-message-ranking-list .error-message-ranking-card").first
            first_toggle = first_card.locator(".error-message-ranking-toggle")
            first_toggle.click()
            assert_equal(first_toggle.get_attribute("aria-expanded"), "true", "expanded first ranking")
            assert_equal(first_card.locator(".error-group-entry").count(), 3, "first ranking source rows")
            first_entry = first_card.locator(".error-group-entry").first
            assert_equal(
                " ".join(first_entry.locator(".error-group-entry-meta").inner_text().split())[:20],
                "ERROR api.jsonl 第 2 行"[:20],
                "first ranked entry source and line",
            )
            expected_first_raw = expected_raw["api.jsonl"][1]
            assert_equal(first_entry.locator("code").inner_text(), expected_first_raw, "expanded original JSONL row")

            first_entry.locator("[data-error-message-ranking-context]").click()
            group_context = page.locator("#error-group-context")
            current_raw = group_context.locator(".context-line.current .context-raw")
            current_raw.wait_for(state="visible", timeout=timeout_ms)
            heading = group_context.locator(".error-group-context-heading span").inner_text()
            if "api.jsonl" not in heading or "第 2 行" not in heading:
                raise AssertionError(f"ranking context source/line mismatch: {heading!r}")
            assert_equal(current_raw.inner_text(), expected_first_raw, "context original JSONL row")
            group_context.locator("[data-error-group-context-back]").click()
            assert_equal(group_context.is_visible(), False, "returned from ranking context")
            assert_equal(
                page.locator("#error-message-ranking-list .error-message-ranking-toggle").first.get_attribute(
                    "aria-expanded"
                ),
                "true",
                "ranking expansion restored after context",
            )

            page.locator("#source-filter").select_option("api.jsonl")
            expected_api_ui = [(message, count) for message, count, _ in API_EXPECTED]
            wait_for_rankings(page, expected_api_ui)
            assert_equal(read_rankings(page), expected_api_ui, "API-source browser rankings")
            assert_equal(
                page.locator("#error-message-ranking-status").inner_text(),
                "命中 3 条完整消息、4 条错误日志",
                "API-source ranking status",
            )

            assert_equal(console_errors, [], "browser console errors")
            assert_equal(page_errors, [], "browser page errors")
            assert_equal(http_errors, [], "HTTP 5xx responses")
            context.close()
        finally:
            browser.close()


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "release" / "logloom",
        help="path to an existing release-mode logloom binary (default: target/release/logloom)",
    )
    parser.add_argument("--timeout", type=float, default=25, help="server startup and browser timeout in seconds")
    return parser.parse_args()


def main():
    arguments = parse_args()
    binary = arguments.binary.expanduser()
    if not binary.is_absolute():
        binary = Path.cwd() / binary
    binary = binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise SystemExit(
            f"Release binary is missing or not executable: {binary}\n"
            "Build it first with `cargo build --release --bin logloom`."
        )
    if arguments.timeout <= 0:
        raise SystemExit("--timeout must be greater than zero")

    with tempfile.TemporaryDirectory(prefix="logloom-error-message-ranking-") as temporary:
        directory = Path(temporary)
        fixture_dir = directory / "fixtures"
        fixture_dir.mkdir()
        expected_raw = write_fixtures(fixture_dir)
        server_log = directory / "server.log"
        process = None
        try:
            process, base_url = start_server(binary, fixture_dir, server_log, arguments.timeout)
            assert_report(
                fetch_json(base_url),
                ALL_EXPECTED,
                7,
                expected_raw,
                "all-source API",
            )
            assert_report(
                fetch_json(base_url, "api.jsonl"),
                API_EXPECTED,
                4,
                expected_raw,
                "API-source API",
            )
            print("PASS: API ranking counts, order, source locations, and raw JSONL rows")
            run_browser(base_url, expected_raw, arguments.timeout)
            print("PASS: browser ranking expansion, source filtering, and original-line context")
        finally:
            stop_server(process)


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise
