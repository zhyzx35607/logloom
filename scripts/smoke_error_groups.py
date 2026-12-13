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
FIXTURES = (FIXTURE_DIR / "api.jsonl", FIXTURE_DIR / "worker.jsonl")
EXPECTED_ERROR_MESSAGE = "database connection pool exhausted for request <num>"
EXPECTED_FATAL_MESSAGE = "worker startup failed after retries attempt <num>"


def fixture_hashes():
    return {path: hashlib.sha256(path.read_bytes()).hexdigest() for path in FIXTURES}


def assert_equal(actual, expected, description):
    if actual != expected:
        raise AssertionError(f"{description}: expected {expected!r}, got {actual!r}")


def read_group_counts(page):
    groups = []
    for button in page.locator("#error-group-list [data-error-group-level]").all():
        level = button.get_attribute("data-error-group-level")
        message = button.get_attribute("data-error-group-message")
        count_text = button.locator(".exception-summary-count").inner_text()
        count = int(re.sub(r"\D", "", count_text))
        groups.append((level, message, count))
    return groups


def wait_for_groups(page, expected):
    page.wait_for_function(
        "expected => {"
        " const buttons = [...document.querySelectorAll('#error-group-list [data-error-group-level]')];"
        " if (buttons.length !== expected.length) return false;"
        " return expected.every((group, index) => buttons[index] &&"
        " buttons[index].dataset.errorGroupLevel === group.level &&"
        " buttons[index].dataset.errorGroupMessage === group.message &&"
        " Number(buttons[index].querySelector('.exception-summary-count').textContent.replace(/\\D/g, '')) === group.count);"
        "}",
        arg=[{"level": level, "message": message, "count": count}
             for (level, message, count) in expected],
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


def run_smoke(binary):
    temporary_dir = Path(tempfile.mkdtemp(prefix="logloom-error-groups-smoke-"))
    server_output = temporary_dir / "server.log"
    bookmark_store = temporary_dir / "bookmarks.json"
    saved_search_store = temporary_dir / "saved-searches.json"
    temporary_fixtures = temporary_dir / "fixtures"
    temporary_fixtures.mkdir()
    for fixture in FIXTURES:
        shutil.copy2(fixture, temporary_fixtures / fixture.name)
    smoke_fixtures = tuple(temporary_fixtures / fixture.name for fixture in FIXTURES)
    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(bookmark_store)
    environment["LOGLOOM_SAVED_SEARCHES"] = str(saved_search_store)
    command = [str(binary), *(str(path) for path in smoke_fixtures), "--no-open"]
    process = None
    screenshot = Path(tempfile.gettempdir()) / f"logloom-error-groups-{os.getpid()}.png"

    try:
        with server_output.open("w", encoding="utf-8") as output:
            process = subprocess.Popen(
                command,
                cwd=ROOT,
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
            raise TimeoutError(
                "Timed out waiting for the release binary to start. Server output:\n"
                + server_output.read_text(encoding="utf-8", errors="replace")
            )

        from playwright.sync_api import sync_playwright

        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(headless=True)
            context = browser.new_context(timezone_id="UTC", viewport={"width": 1440, "height": 1100})
            page = context.new_page()
            page.goto(base_url, wait_until="domcontentloaded")
            page.wait_for_function(
                "document.querySelector('#source-filter option[value]')?.value !== undefined"
                " && [...document.querySelectorAll('#source-filter option')].some(option => option.value.endsWith('api.jsonl'))",
                timeout=10_000,
            )

            initial_groups = [
                ("ERROR", EXPECTED_ERROR_MESSAGE, 12),
                ("FATAL", EXPECTED_FATAL_MESSAGE, 3),
                ("CRITICAL", "certificate signature mismatch", 1),
            ]
            wait_for_groups(page, initial_groups)
            assert_equal(read_group_counts(page), initial_groups, "ordered all-source error groups")
            normalized_group_text = page.locator(
                "#error-group-list [data-error-group-level] .exception-summary-text"
            ).all_text_contents()
            assert_equal(normalized_group_text, [group[1] for group in initial_groups], "normalized group labels")
            print("PASS: all-source groups are ordered ERROR/FATAL/CRITICAL with counts 12/3/1")

            api_source = find_source_value(page, "api.jsonl")
            page.locator("#source-filter").select_option(api_source)
            api_groups = [
                ("ERROR", EXPECTED_ERROR_MESSAGE, 8),
                ("FATAL", EXPECTED_FATAL_MESSAGE, 2),
            ]
            wait_for_groups(page, api_groups)
            assert_equal(read_group_counts(page), api_groups, "ordered API-only error groups")
            print("PASS: source filter reports API group counts 8/2")

            page.locator("#source-filter").select_option("")
            wait_for_groups(page, initial_groups)
            assert_equal(read_group_counts(page), initial_groups, "restored all-source error groups")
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
            print("PASS: ERROR results are ID-sorted from api.jsonl #2 through worker.jsonl #4")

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
            print("PASS: selecting ERROR and the 10:03–10:06 UTC range returns four API entries")

            target_card = page.locator("#results-list .log-card").filter(
                has=page.locator(".log-line", has_text=re.compile(r"^#5$"))
            )
            assert_equal(target_card.count(), 1, "API source line 5 result")
            target_card.scroll_into_view_if_needed()
            target_card_top = target_card.bounding_box()["y"]
            target_card.locator(".log-row").click()
            raw_line = FIXTURES[0].read_text(encoding="utf-8").splitlines()[4]
            target_card.locator(".context-content").get_by_text(raw_line, exact=True).wait_for(timeout=10_000)
            line_number = target_card.locator(".context-line.current .context-number").inner_text()
            assert_equal(line_number, "5", "expanded context source line number")
            context_raw = target_card.locator(".context-line.current .context-raw").inner_text()
            assert_equal(context_raw, raw_line, "expanded original log line")
            restored_card_top = target_card.bounding_box()["y"]
            if abs(restored_card_top - target_card_top) > 2:
                raise AssertionError(
                    f"Expanded original line moved the result position: {target_card_top} -> {restored_card_top}"
                )
            print("PASS: original JSONL line resolves to api.jsonl #5 without losing its result position")

            group_panel.screenshot(path=str(screenshot))
            context.close()
            browser.close()

        print(f"Started: {shlex.join(command)}")
        print("PASS: smoke checks completed against the release binary")
        print(f"Screenshot: {screenshot}")
    except ImportError as error:
        raise RuntimeError(
            "Playwright for Python is required; install it with `python3 -m pip install playwright`."
        ) from error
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
    arguments = parser.parse_args()
    binary = arguments.binary.expanduser().resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise SystemExit(
            f"Release binary is missing or not executable: {binary}\n"
            "Build it first with `cargo build --release --bin logloom`."
        )

    original_hashes = fixture_hashes()
    run_smoke(binary)
    final_hashes = fixture_hashes()
    if original_hashes != final_hashes:
        raise AssertionError("Smoke run modified one or more example log fixtures.")
    print("PASS: example log files remain unchanged")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"FAIL: {error}", file=sys.stderr)
        raise
