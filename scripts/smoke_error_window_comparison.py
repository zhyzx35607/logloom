#!/usr/bin/env python3
"""Run a deterministic API and browser smoke test for error-window comparison."""

import argparse
import json
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.parse import urlencode
from urllib.request import Request, urlopen


FIXTURE = [
    {"timestamp": "2026-12-14T10:00:30Z", "level": "ERROR", "msg": "queue timeout request_id=redacted-base-01"},
    {"timestamp": "2026-12-14T10:00:40Z", "level": "ERROR", "msg": "cache miss burst"},
    {"timestamp": "2026-12-14T10:01:40Z", "level": "ERROR", "msg": "cache miss burst"},
    {"timestamp": "2026-12-14T10:02:40Z", "level": "ERROR", "msg": "cache miss burst"},
    {"timestamp": "2026-12-14T10:03:40Z", "level": "ERROR", "msg": "cache miss burst"},
    {"timestamp": "2026-12-14T11:00:10Z", "level": "ERROR", "msg": "queue timeout request_id=redacted-incident-01"},
    {"timestamp": "2026-12-14T11:01:10Z", "level": "ERROR", "msg": "queue timeout request_id=redacted-incident-02"},
    {"timestamp": "2026-12-14T11:01:30Z", "level": "ERROR", "msg": "cache miss burst"},
    {"timestamp": "2026-12-14T11:01:50Z", "level": "CRITICAL", "msg": "new circuit breaker open"},
    {"timestamp": "2026-12-14T10:01:00Z", "level": "WARN", "msg": "synthetic warning is excluded"},
    {"timestamp": "2026-12-14T12:00:00Z", "level": "ERROR", "msg": "outside both windows"},
]

WINDOWS = {
    "baseline_from": "2026-12-14T10:00:00Z",
    "baseline_to": "2026-12-14T10:03",
    "incident_from": "2026-12-14T11:00:00Z",
    "incident_to": "2026-12-14T11:01",
}


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--output-dir", required=True, type=Path)
    return parser.parse_args()


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def request_json(url, payload=None):
    data = None if payload is None else json.dumps(payload, ensure_ascii=False).encode("utf-8")
    request = Request(
        url,
        data=data,
        headers={"Content-Type": "application/json"} if data is not None else {},
    )
    with urlopen(request, timeout=10) as response:
        return json.loads(response.read().decode("utf-8"))


def wait_for_server(process, stdout_path, timeout=15):
    url_pattern = re.compile(r"http://127\.0\.0\.1:\d+/")
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"logloom exited during startup with code {process.returncode}")
        match = url_pattern.search(stdout_path.read_text(encoding="utf-8", errors="replace"))
        if match:
            return match.group(0)
        time.sleep(0.1)
    raise TimeoutError("logloom did not print its local server URL within 15 seconds")


def validate_comparison(comparison, imported_source):
    assert comparison["baseline"]["duration_seconds"] == 240.0, comparison["baseline"]
    assert comparison["incident"]["duration_seconds"] == 120.0, comparison["incident"]
    assert comparison["baseline"]["count"] == 5, comparison["baseline"]
    assert comparison["incident"]["count"] == 4, comparison["incident"]
    groups = {
        (group["level"], group["normalized_message"]): group
        for group in comparison["groups"]
    }
    added = groups[("critical", "new circuit breaker open")]
    increased = groups[("error", "queue timeout request_id=<请求编号>")]
    decreased = groups[("error", "cache miss burst")]
    assert (added["kind"], added["baseline_count"], added["incident_count"]) == ("added", 0, 1), added
    assert (increased["kind"], increased["baseline_count"], increased["incident_count"]) == ("increased", 1, 2), increased
    assert (increased["baseline_per_minute"], increased["incident_per_minute"]) == (0.25, 1.0), increased
    assert (decreased["kind"], decreased["baseline_count"], decreased["incident_count"]) == ("decreased", 4, 1), decreased
    assert (decreased["baseline_per_minute"], decreased["incident_per_minute"]) == (1.0, 0.5), decreased
    for group in (added, increased, decreased):
        for entry in group["baseline_entries"] + group["incident_entries"]:
            assert entry["source"] == imported_source, entry
            assert entry["line_number"] > 0, entry
            assert "redacted-" in entry["raw"] or group is not increased, entry
    assert "redacted-base-01" in increased["baseline_entries"][0]["raw"], increased
    assert "redacted-incident-01" in increased["incident_entries"][0]["raw"], increased
    assert all(
        "outside both windows" not in entry["raw"]
        and "synthetic warning is excluded" not in entry["raw"]
        for group in comparison["groups"]
        for entry in group["baseline_entries"] + group["incident_entries"]
    ), comparison["groups"]
    return groups


def run_browser_check(base_url, output_dir):
    from playwright.sync_api import sync_playwright

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            page = browser.new_page(viewport={"width": 1440, "height": 1200}, timezone_id="UTC")
            page.goto(base_url, wait_until="domcontentloaded", timeout=15000)
            page.locator("#compare-nav").click()
            page.locator("#compare-view").wait_for(state="visible", timeout=10000)
            page.locator("#window-baseline-from").fill("2026-12-14T10:00")
            page.locator("#window-baseline-to").fill("2026-12-14T10:03")
            page.locator("#window-incident-from").fill("2026-12-14T11:00")
            page.locator("#window-incident-to").fill("2026-12-14T11:01")
            page.locator("#window-compare-run").click()
            page.wait_for_function(
                "document.querySelector('#window-compare-status').textContent.includes('比较完成')",
                timeout=15000,
            )
            for kind, label in (("added", "新增"), ("increased", "速率上升"), ("decreased", "速率下降")):
                card = page.locator(f".window-diff-card.{kind}")
                assert card.count() == 1, f"expected one {kind} card, got {card.count()}"
                assert card.locator(".window-diff-status").inner_text() == label
                card.locator(".window-diff-trigger").click()
            results = page.locator("#window-compare-results")
            results.screenshot(path=str(output_dir / "error-window-comparison.png"), animations="disabled")
            return {
                "screenshot": "error-window-comparison.png",
                "visible_statuses": ["新增", "速率上升", "速率下降"],
                "page_status": page.locator("#window-compare-status").inner_text(),
            }
        finally:
            browser.close()


def main():
    args = parse_args()
    args.output_dir.mkdir(parents=True, exist_ok=True)
    codes = {
        "binary_check": None,
        "server_start": None,
        "api_import": None,
        "api_comparison": None,
        "browser": None,
        "server_process_exit": None,
        "smoke": None,
    }
    result = {"fixture": FIXTURE, "windows": WINDOWS}
    process = None
    temp_dir = None
    failure = None
    stdout_path = args.output_dir / "server.stdout.log"
    stderr_path = args.output_dir / "server.stderr.log"
    try:
        if not args.binary.is_file() or not args.binary.stat().st_mode & 0o111:
            codes["binary_check"] = 1
            raise FileNotFoundError(f"executable logloom binary not found: {args.binary}")
        codes["binary_check"] = 0
        temp_dir = tempfile.TemporaryDirectory(prefix="logloom-error-window-smoke-")
        empty_log = Path(temp_dir.name) / "empty.log"
        empty_log.touch()
        with stdout_path.open("w", encoding="utf-8") as stdout_file, stderr_path.open("w", encoding="utf-8") as stderr_file:
            process = subprocess.Popen(
                [str(args.binary.resolve()), str(empty_log), "--no-open"],
                stdout=stdout_file,
                stderr=stderr_file,
                text=True,
            )
            try:
                base_url = wait_for_server(process, stdout_path)
                codes["server_start"] = 0
            except Exception:
                codes["server_start"] = 1
                raise
            result["server_url"] = base_url
            try:
                imported = request_json(
                    base_url + "api/import",
                    {"name": "error-window-smoke.jsonl", "content": "\n".join(json.dumps(row) for row in FIXTURE) + "\n"},
                )
                assert imported["count"] == len(FIXTURE), imported
                codes["api_import"] = 0
                result["import"] = imported
            except Exception:
                codes["api_import"] = 1
                raise
            try:
                comparison = request_json(base_url + "api/error-window-comparison?" + urlencode(WINDOWS))
                groups = validate_comparison(comparison, imported["source"])
                codes["api_comparison"] = 0
                result["comparison"] = comparison
                result["group_kinds"] = {
                    f"{level}:{message}": group["kind"]
                    for (level, message), group in groups.items()
                }
            except Exception:
                codes["api_comparison"] = 1
                raise
            try:
                result["browser"] = run_browser_check(base_url, args.output_dir)
                codes["browser"] = 0
            except Exception:
                codes["browser"] = 1
                raise
    except Exception as error:
        failure = f"{type(error).__name__}: {error}"
        print(f"错误时段对比冒烟验证失败：{failure}", file=sys.stderr)
    finally:
        if process is not None:
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=5)
            codes["server_process_exit"] = process.returncode
        if temp_dir is not None:
            temp_dir.cleanup()
        exit_code = 1 if failure else 0
        codes["smoke"] = exit_code
        result["failure"] = failure
        result["exit_codes"] = dict(codes)
        write_json(args.output_dir / "result.json", result)
        with (args.output_dir / "exit-codes.txt").open("w", encoding="utf-8") as exit_file:
            for name, code in codes.items():
                value = "not_run" if code is None else code
                note = " (expected SIGTERM cleanup)" if name == "server_process_exit" and code == -15 else ""
                exit_file.write(f"{name}={value}{note}\n")
        if failure is None:
            print(f"错误时段对比 API、UI、速率与截图验证通过：{args.output_dir}")
    return 1 if failure else 0


if __name__ == "__main__":
    raise SystemExit(main())
