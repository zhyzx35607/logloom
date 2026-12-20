#!/usr/bin/env python3

import argparse
import hashlib
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
FIXTURE_DIR = ROOT / "examples" / "error_groups"
FIXTURES = tuple(FIXTURE_DIR / name for name in ("api.jsonl", "worker.jsonl", "quiet.jsonl"))
EXPECTED_ERROR_MESSAGE = "database connection pool exhausted for request <request_id>"
EXPECTED_FATAL_MESSAGES = [
    "worker startup failed after retries attempt 31",
    "worker startup failed after retries attempt 32",
    "worker startup failed after retries attempt 33",
]
EMPTY_GROUPS_MESSAGE = (
    "没有匹配当前条件的错误日志。请调整服务、级别或时间范围，"
    "或重置分组条件；同时检查上方日志搜索条件。"
)


def fixture_hashes():
    return {path: hashlib.sha256(path.read_bytes()).hexdigest() for path in FIXTURES}


def assert_equal(actual, expected, description):
    if actual != expected:
        raise AssertionError(f"{description}: expected {expected!r}, got {actual!r}")


def read_group_counts(page):
    groups = []
    cards = page.locator("#error-group-list .error-group-card")
    for card in cards.all():
        button = card.locator("[data-error-group-filter]")
        level = button.get_attribute("data-error-group-level")
        message = button.get_attribute("data-error-group-message")
        count_text = card.locator(".error-group-toggle .exception-summary-count").inner_text()
        count = int(re.sub(r"\D", "", count_text))
        groups.append((level, message, count))
    return groups


def wait_for_groups(page, expected):
    page.wait_for_function(
        "expected => {"
        " const buttons = [...document.querySelectorAll('#error-group-list [data-error-group-filter]')];"
        " if (buttons.length !== expected.length) return false;"
        " return expected.every((group, index) => {"
        " const button = buttons[index];"
        " const card = button?.closest('.error-group-card');"
        " const count = card?.querySelector('.error-group-toggle .exception-summary-count');"
        " return button && card && count && button.dataset.errorGroupLevel === group.level &&"
        " button.dataset.errorGroupMessage === group.message &&"
        " Number(count.textContent.replace(/\\D/g, '')) === group.count;"
        " });"
        "}",
        arg=[{"level": level, "message": message, "count": count}
             for level, message, count in expected],
        timeout=10_000,
    )


def wait_for_result_count(page, count):
    page.wait_for_function(
        "expected => document.querySelector('#result-count')?.textContent.trim() === String(expected)",
        arg=count,
        timeout=10_000,
    )


def find_source_value(page, filename):
    options = page.locator("#source-filter option").evaluate_all(
        "options => options.map(option => ({label: option.textContent.trim(), value: option.value}))"
    )
    for option in options:
        if Path(option["value"]).name == filename:
            return option["value"]
    raise AssertionError(f"Could not find source option for {filename}: {options!r}")


def read_result_identity(card):
    return {
        "id": int(card.get_attribute("data-id")),
        "source": Path(card.locator(".log-source").inner_text()).name,
        "line": card.locator(".log-line").inner_text(),
    }


def wait_for_empty_groups(page):
    page.wait_for_function(
        "expected => {"
        " const list = document.querySelector('#error-group-list');"
        " const empty = list?.querySelector('.exception-summary-empty');"
        " return list && !list.querySelector('.error-group-card') && empty?.textContent.trim() === expected;"
        "}",
        arg=EMPTY_GROUPS_MESSAGE,
        timeout=10_000,
    )


def run_smoke(binary, screenshots_dir):
    temporary_dir = Path(tempfile.mkdtemp(prefix="logloom-error-groups-smoke-"))
    server_output = temporary_dir / "server.log"
    bookmark_store = temporary_dir / "bookmarks.json"
    saved_search_store = temporary_dir / "saved-searches.json"
    temporary_fixtures = temporary_dir / "fixtures"
    temporary_fixtures.mkdir()
    for fixture in FIXTURES:
        shutil.copy2(fixture, temporary_fixtures / fixture.name)

    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(bookmark_store)
    environment["LOGLOOM_SAVED_SEARCHES"] = str(saved_search_store)
    command = [str(binary), *(fixture.name for fixture in FIXTURES), "--no-open"]
    process = None
    screenshot_dir = screenshots_dir or Path(tempfile.gettempdir()) / f"logloom-error-groups-{os.getpid()}"
    group_screenshot = screenshot_dir / "error-groups.png"
    context_screenshot = screenshot_dir / "error-groups-context.png"

    try:
        with server_output.open("w", encoding="utf-8") as output:
            process = subprocess.Popen(
                command,
                cwd=temporary_fixtures,
                env=environment,
                stdout=output,
                stderr=subprocess.STDOUT,
                text=True,
            )

        base_url = None
        url_pattern = re.compile(r"http://127\.0\.0\.1:\d+/?")
        for _ in range(100):
            output_text = server_output.read_text(encoding="utf-8", errors="replace")
            match = url_pattern.search(output_text)
            if match:
                base_url = match.group(0)
                break
            if process.poll() is not None:
                raise RuntimeError(f"Release binary exited during startup:\n{output_text}")
            time.sleep(0.1)
        if not base_url:
            output_text = server_output.read_text(encoding="utf-8", errors="replace")
            raise TimeoutError(f"Timed out waiting for the release binary to start. Server output:\n{output_text}")

        try:
            from playwright.sync_api import sync_playwright
        except ImportError as error:
            raise RuntimeError(
                "Playwright for Python is required; install it with `python3 -m pip install playwright`."
            ) from error

        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(headless=True)
            context = browser.new_context(timezone_id="UTC", viewport={"width": 1440, "height": 1100})
            page = context.new_page()
            console_errors = []
            page_errors = []
            http_errors = []
            page.on("console", lambda message: console_errors.append(message.text) if message.type == "error" else None)
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on("response", lambda response: http_errors.append(f"{response.status} {response.url}") if response.status >= 500 else None)
            page.goto(base_url, wait_until="domcontentloaded")
            page.wait_for_function(
                "[...document.querySelectorAll('#source-filter option')]"
                ".some(option => option.value.endsWith('api.jsonl'))",
                timeout=10_000,
            )

            expected_groups = [
                ("ERROR", EXPECTED_ERROR_MESSAGE, 12),
                ("CRITICAL", "certificate signature mismatch", 1),
                *(("FATAL", message, 1) for message in EXPECTED_FATAL_MESSAGES),
            ]
            wait_for_groups(page, expected_groups)
            assert_equal(read_group_counts(page), expected_groups, "all-source error groups and counts")

            first_location = page.locator("#error-group-list .error-group-card").first.locator(
                ".error-group-first-location"
            )
            assert_equal(
                " ".join(first_location.inner_text().split()),
                "首次出现 api.jsonl · 第 2 行 2026-12-10 10:00:00Z",
                "first ERROR location",
            )
            last_location = page.locator("#error-group-list .error-group-card").first.locator(
                ".error-group-last-location"
            )
            assert_equal(
                " ".join(last_location.inner_text().split()),
                "最近出现 worker.jsonl · 第 4 行 2026-12-10 10:11:00Z",
                "most recent ERROR location",
            )

            screenshot_dir.mkdir(parents=True, exist_ok=True)
            page.locator('section[aria-label="错误日志分组筛选"]').screenshot(path=str(group_screenshot))

            error_card = page.locator("#error-group-list .error-group-card").first
            error_card.locator("[data-error-group-toggle]").click()
            assert_equal(
                error_card.locator("[data-error-group-toggle]").get_attribute("aria-expanded"),
                "true",
                "expanded ERROR group",
            )
            assert_equal(error_card.locator(".error-group-entry").count(), 12, "expanded ERROR entries")

            first_entry = error_card.locator(".error-group-entry").first
            assert_equal(
                " ".join(first_entry.locator(".error-group-entry-meta").inner_text().split()),
                "api.jsonl 第 2 行 2026-12-10 10:00:00Z",
                "first grouped log entry location",
            )
            expected_raw_line = FIXTURES[0].read_text(encoding="utf-8").splitlines()[1]
            assert_equal(first_entry.locator("code").inner_text(), expected_raw_line, "grouped original log line")

            first_entry.locator("[data-error-group-context]").click()
            group_context = page.locator("#error-group-context")
            current_raw_line = group_context.locator(".context-line.current .context-raw")
            current_raw_line.wait_for(timeout=10_000)
            assert_equal(
                group_context.locator(".error-group-context-heading span").inner_text(),
                "api.jsonl · 第 2 行 · 2026-12-10 10:00:00Z",
                "group context first location",
            )
            assert_equal(current_raw_line.inner_text(), expected_raw_line, "group context original log line")
            page.locator('section[aria-label="错误日志分组筛选"]').screenshot(path=str(context_screenshot))
            group_context.locator("[data-error-group-context-back]").click()
            assert_equal(group_context.is_visible(), False, "closed group context")

            api_source = find_source_value(page, "api.jsonl")
            page.locator("#source-filter").select_option(api_source)
            api_groups = [
                ("ERROR", EXPECTED_ERROR_MESSAGE, 8),
                *(("FATAL", message, 1) for message in EXPECTED_FATAL_MESSAGES[:2]),
            ]
            wait_for_groups(page, api_groups)
            assert_equal(read_group_counts(page), api_groups, "ordered API-only error groups")

            page.locator("#source-filter").select_option("")
            wait_for_groups(page, expected_groups)
            assert_equal(read_group_counts(page), expected_groups, "restored all-source error groups")
            group_panel = page.locator("#error-group-list")
            group_panel.scroll_into_view_if_needed()
            group_scroll_position = page.evaluate("window.scrollY")
            error_group = page.locator(
                '#error-group-list [data-error-group-level="ERROR"]'
                f'[data-error-group-message="{EXPECTED_ERROR_MESSAGE}"]'
            )
            error_group.click()
            wait_for_result_count(page, 12)
            assert_equal(page.evaluate("window.scrollY"), group_scroll_position, "position after selecting a group")
            cards = page.locator("#results-list .log-card")
            identities = [read_result_identity(card) for card in cards.all()]
            result_ids = [identity["id"] for identity in identities]
            assert_equal(result_ids, sorted(result_ids), "ERROR results ordered by increasing ID")
            assert_equal(
                (identities[0]["source"], identities[0]["line"]),
                ("api.jsonl", "#2"),
                "first ERROR result",
            )
            assert_equal(
                (identities[-1]["source"], identities[-1]["line"]),
                ("worker.jsonl", "#4"),
                "last ERROR result",
            )

            page.locator("#from-filter").fill("2026-12-10T10:03")
            page.locator("#from-filter").dispatch_event("change")
            page.locator("#to-filter").fill("2026-12-10T10:06")
            page.locator("#to-filter").dispatch_event("change")
            wait_for_result_count(page, 4)
            cards = page.locator("#results-list .log-card")
            assert_equal(cards.count(), 4, "time-filtered visible result count")
            filtered_identities = [read_result_identity(card) for card in cards.all()]
            assert_equal(
                [(identity["source"], identity["line"]) for identity in filtered_identities],
                [("api.jsonl", f"#{line}") for line in range(5, 9)],
                "time-filtered entries",
            )

            target_card = page.locator("#results-list .log-card").filter(
                has=page.locator(".log-line", has_text=re.compile(r"^#5$"))
            )
            assert_equal(target_card.count(), 1, "API source line 5 result")
            target_card.scroll_into_view_if_needed()
            target_card_top = target_card.bounding_box()["y"]
            target_card.locator(".log-row").click()
            raw_line = FIXTURES[0].read_text(encoding="utf-8").splitlines()[4]
            target_card.locator(".context-content").get_by_text(raw_line, exact=True).wait_for(timeout=10_000)
            line_number = target_card.locator(".result-context-line.is-match .result-context-number").inner_text()
            assert_equal(line_number, "第 5 行", "expanded context source line number")
            context_raw = target_card.locator(".result-context-line.is-match .result-context-raw").inner_text()
            assert_equal(context_raw, raw_line, "expanded original log line")
            restored_card_top = target_card.bounding_box()["y"]
            if abs(restored_card_top - target_card_top) > 2:
                raise AssertionError(
                    f"Expanded original line moved the result position: {target_card_top} -> {restored_card_top}"
                )

            quiet_source = find_source_value(page, "quiet.jsonl")
            page.locator("#source-filter").select_option(quiet_source)
            wait_for_empty_groups(page)
            assert_equal(
                page.locator("#error-group-list .exception-summary-empty").inner_text(),
                EMPTY_GROUPS_MESSAGE,
                "empty-source error-group message",
            )
            assert_equal(console_errors, [], "browser console errors")
            assert_equal(page_errors, [], "browser page errors")
            assert_equal(http_errors, [], "HTTP 5xx responses")

            context.close()
            browser.close()

        print(f"Started: {shlex.join(command)}")
        print("PASS: all-source error groups and their counts match the fixtures")
        print("PASS: the most frequent ERROR first appeared in api.jsonl line 2")
        print("PASS: the most frequent ERROR last appeared in worker.jsonl line 4")
        print("PASS: expanding the group exposes the original JSONL line and its context")
        print("PASS: source, group, and timestamp filters return the expected locations")
        print("PASS: the ordinary result card opens its original line without shifting position")
        print("PASS: quiet.jsonl displays the empty error-groups message")
        print("PASS: browser console/page errors and HTTP 5xx responses are absent")
        print(f"Screenshot: {group_screenshot}")
        print(f"Screenshot: {context_screenshot}")
    finally:
        if process is not None and process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
        shutil.rmtree(temporary_dir, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser(description="Smoke-test error grouping with the real Logloom UI.")
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "release" / "logloom",
        help="path to a release-mode logloom binary (default: target/release/logloom)",
    )
    parser.add_argument(
        "--screenshots-dir",
        type=Path,
        help="directory for the real-browser screenshots (default: a temporary directory)",
    )
    arguments = parser.parse_args()
    binary = arguments.binary.expanduser().resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise SystemExit(
            f"Release binary is missing or not executable: {binary}\n"
            "Build it first with `cargo build --release --bin logloom`."
        )

    original_hashes = fixture_hashes()
    screenshots_dir = arguments.screenshots_dir.expanduser().resolve() if arguments.screenshots_dir else None
    run_smoke(binary, screenshots_dir)
    if original_hashes != fixture_hashes():
        raise AssertionError("Smoke run modified one or more example log fixtures.")
    print("PASS: example log files remain unchanged")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise
