#!/usr/bin/env python3
"""Verify error-peak navigation against a real release server and capture evidence."""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import parse_qsl, urlsplit

from playwright.sync_api import expect, sync_playwright


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tests/fixtures/time-spike-navigation.jsonl"


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def run_checks(binary, artifacts, directory):
    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(directory / "bookmarks.json")
    environment["LOGLOOM_SAVED_SEARCHES"] = str(directory / "saved-searches.json")
    shutil.copyfile(FIXTURE, directory / FIXTURE.name)
    server_log = directory / "server.log"
    with server_log.open("w") as output:
        server = subprocess.Popen(
            [str(binary), FIXTURE.name, "--no-open"],
            cwd=directory, env=environment, stdout=output, stderr=subprocess.STDOUT,
        )
        try:
            deadline = time.monotonic() + 30
            while time.monotonic() < deadline:
                match = re.search(r"http://127\.0\.0\.1:\d+", server_log.read_text())
                if match:
                    return verify_browser(match.group(0), binary, artifacts)
                if server.poll() is not None:
                    raise RuntimeError(server_log.read_text())
                time.sleep(0.1)
            raise TimeoutError("Release server did not start within 30 seconds")
        finally:
            server.terminate()
            try:
                server.wait(timeout=5)
            except subprocess.TimeoutExpired:
                server.kill()
                server.wait(timeout=5)


def verify_browser(base_url, binary, artifacts):
    stages, searches, browser_errors = [], [], []
    evidence = {
        "captured_at_utc": datetime.now(timezone.utc).isoformat(),
        "binary_sha256": sha256(binary),
        "source_sha256": {
            name: sha256(ROOT / name) for name in (
                "src/volume_timeline/mod.rs", "web/app.js", "web/index.html",
                "tests/fixtures/time-spike-navigation.jsonl",
                "tests/time_spike_navigation_browser.py",
            )
        },
        "timezone": "UTC",
        "stages": stages,
    }
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            evidence["browser_version"] = browser.version
            page = browser.new_page(viewport={"width": 1680, "height": 1180}, timezone_id="UTC", locale="zh-CN")
            page.set_default_timeout(15_000)
            page.on("pageerror", lambda error: browser_errors.append(str(error)))
            page.on("response", lambda response: browser_errors.append(f"HTTP {response.status}: {response.url}")
                    if response.status >= 500 else None)
            page.on("request", lambda request: searches.append(dict(parse_qsl(urlsplit(request.url).query)))
                    if urlsplit(request.url).path == "/api/search" else None)
            page.goto(base_url, wait_until="networkidle")
            for name in ("app.js", "index.html"):
                response = page.request.get(f"{base_url}/{'' if name == 'index.html' else name}")
                assert response.ok
                assert response.body() == (ROOT / "web" / name).read_bytes(), f"Stale embedded asset: {name}"

            def api(path):
                response = page.request.get(base_url + path)
                assert response.ok, f"API failed: {path}"
                return response.json()

            def checkpoint(name, expected_ids, screenshot=True):
                page.wait_for_load_state("networkidle")
                cards = page.locator("#results-list .log-card")
                expect(cards).to_have_count(len(expected_ids))
                result_ids = cards.evaluate_all("cards => cards.map(card => Number(card.dataset.id))")
                assert result_ids == expected_ids, (name, result_ids, expected_ids)
                record = {
                    "name": name, "result_ids": result_ids,
                    "filters": {selector: page.locator(f"#{selector}").input_value() for selector in (
                        "query-input", "level-filter", "from-filter", "to-filter",
                    )},
                    "last_search": searches[-1],
                    "summary": page.locator("#timeline-summary").inner_text(),
                    "status": page.locator("#timeline-status").inner_text(),
                    "buckets": page.locator(".timeline-bucket").evaluate_all(
                        "buckets => buckets.map(bucket => ({label: bucket.ariaLabel, selected: bucket.ariaPressed}))"
                    ),
                }
                if screenshot:
                    image = artifacts / f"{name}.png"
                    page.screenshot(path=str(image), full_page=True, animations="disabled")
                    record.update(screenshot=image.name, screenshot_sha256=sha256(image))
                stages.append(record)
                return record

            timeline = api("/api/timeline?granularity=minute")
            evidence["timeline"] = timeline
            assert [bucket["count"] for bucket in timeline["buckets"]] == [5, 1, 0, 3]
            assert [bucket["errors"] for bucket in timeline["buckets"]] == [4, 0, 0, 2]
            assert (timeline["timestamped_count"], timeline["untimestamped_count"],
                    timeline["missing_timestamp_count"], timeline["invalid_timestamp_count"]) == (9, 2, 1, 1)
            page.locator("#timeline-granularity").select_option("minute")
            expect(page.locator("#timeline-summary")).to_contain_text("无时间戳 1 条，解析失败 1 条")
            checkpoint("01-overview", list(range(11)))

            page.locator("#timeline-untimestamped").click()
            expect(page.locator("#timeline-untimestamped")).to_have_attribute("aria-pressed", "true")
            page.locator('.log-card[data-id="6"] .expand-hint').click()
            expect(page.locator('.log-card[data-id="6"] .result-context-raw')).to_contain_text([
                '"timestamp":"not-a-timestamp"', '"message":"demo-spike missing timestamp row"',
            ])
            checkpoint("02-unrecognized", [6, 7])
            page.locator("#timeline-untimestamped").click()
            expect(page.locator("#results-list .log-card")).to_have_count(11)

            page.locator('.timeline-bucket[data-index="0"]').click()
            checkpoint("boundary-first-bucket", [0, 1, 2, 8, 9], screenshot=False)
            page.locator('.timeline-bucket[data-index="1"]').click()
            expect(page.locator('.log-card[data-id="3"] .result-context-line.is-match .result-context-raw')).to_have_text(
                FIXTURE.read_text().splitlines()[3]
            )
            checkpoint("03-exact-boundary", [3])
            page.locator("#timeline-reset").click()
            expect(page.locator("#results-list .log-card")).to_have_count(11)

            page.locator("#query-input").fill("demo-spike")
            page.locator("#level-filter").select_option("ERROR")
            page.locator("#from-filter").fill("2026-12-14T10:00:00")
            page.locator("#to-filter").fill("2026-12-14T10:03:02")
            page.locator("#query-input").press("Enter")
            baseline = checkpoint("04-original-filters", [0, 1, 2, 4, 5])
            expect(page.locator(".timeline-bucket.has-errors")).to_have_count(2)
            expect(page.locator('.timeline-bucket[data-index="0"] .timeline-bucket-errors')).to_have_text("异常 3")
            expect(page.locator('.timeline-bucket[data-index="3"] .timeline-bucket-errors')).to_have_text("异常 2")

            for index, expected_ids, focus_id, name in (
                (0, [0, 1, 2], 0, "05-first-peak"),
                (3, [4, 5], 4, "06-second-peak"),
            ):
                page.locator(f'.timeline-bucket[data-index="{index}"]').click()
                expect(page.locator(f'.timeline-bucket[data-index="{index}"]')).to_have_attribute("aria-pressed", "true")
                expect(page.locator(f'.log-card[data-id="{focus_id}"] .result-context-line.is-match .result-context-raw')).to_have_text(
                    FIXTURE.read_text().splitlines()[focus_id]
                )
                if index == 0:
                    expect(page.locator('.log-card[data-id="0"] .context-content')).to_contain_text("10:00:59.999999999Z")
                selected = checkpoint(name, expected_ids)
                assert selected["filters"]["query-input"] == "demo-spike"
                assert selected["filters"]["level-filter"] == "ERROR"
                assert selected["last_search"]["q"] == "demo-spike"
                assert selected["last_search"]["level"] == "ERROR"
                bucket = timeline["buckets"][index]
                assert float(selected["last_search"]["from"]) == bucket["start"]
                assert bucket["start"] < float(selected["last_search"]["to"]) < bucket["end"]

            page.locator("#timeline-reset").click()
            expect(page.locator("#timeline-reset")).to_be_hidden()
            restored = checkpoint("07-restored-filters", baseline["result_ids"])
            assert restored["filters"] == baseline["filters"]
            assert restored["last_search"] == baseline["last_search"]
            assert not browser_errors, browser_errors
            evidence["browser_errors"] = browser_errors
            evidence["passed"] = True
        finally:
            browser.close()
    return evidence


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/logloom")
    parser.add_argument("--artifact-dir", type=Path, default=ROOT / "docs/time-spike-navigation/evidence")
    args = parser.parse_args()
    args.artifact_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="logloom-spike-browser-") as temporary:
        evidence = run_checks(args.binary.resolve(), args.artifact_dir, Path(temporary))
    (args.artifact_dir / "browser-results.json").write_text(json.dumps(evidence, ensure_ascii=False, indent=2) + "\n")
    print("真实 release 浏览器验收通过：双峰、纳秒边界、未知时间计数、保留筛选与恢复结果。")


if __name__ == "__main__":
    main()
