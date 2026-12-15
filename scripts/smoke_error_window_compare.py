#!/usr/bin/env python3
"""通过真实 API 和浏览器验证错误日志时间段比较。"""

import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.error import URLError
from urllib.parse import urlencode, urlsplit, urlunsplit
from urllib.request import urlopen


ROOT = Path(__file__).resolve().parents[1]
WINDOWS = {
    "before_from": "2026-12-01T10:00:00Z",
    "before_to": "2026-12-01T11:00:00Z",
    "after_from": "2026-12-01T12:00:00Z",
    "after_to": "2026-12-01T13:00:00Z",
}
UNCHANGED_MESSAGE = "TypeError: request expired"


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_BINARY", "target/release/logloom")),
        help="要启动的 logloom 可执行文件",
    )
    parser.add_argument(
        "--screenshot",
        type=Path,
        default=Path(os.environ.get("TMPDIR", tempfile.gettempdir())) / "logloom-window-compare.png",
        help="浏览器比较结果截图保存路径",
    )
    parser.add_argument(
        "--empty-screenshot",
        type=Path,
        help="浏览器中文空状态截图保存路径",
    )
    parser.add_argument(
        "--comparison-json",
        type=Path,
        help="保存真实比较 API 输出的 JSON 文件路径",
    )
    parser.add_argument("--timeout", type=float, default=20.0, help="服务和浏览器超时秒数（默认：20）")
    parser.add_argument(
        "--launch",
        action="store_true",
        help="启动 Chromium 并验证比较结果和原始日志下钻",
    )
    return parser.parse_args()


def json_line(timestamp, level, message, marker=None):
    record = {"timestamp": timestamp, "level": level, "message": message}
    if marker is not None:
        record["marker"] = marker
    return json.dumps(record, ensure_ascii=False)


def write_fixtures(directory):
    fixtures = {
        "api.jsonl": [
            json_line(WINDOWS["before_from"], "ERROR", "ValueError: database unavailable request_id=before-api-start", "before-api-start"),
            json_line("2026-12-01T10:30:00Z", "ERROR", "ValueError: database unavailable request_id=before-api-mid", "before-api-mid"),
            json_line(WINDOWS["before_to"], "ERROR", "OSError: before boundary failed request_id=before-only", "before-only-boundary"),
            json_line(WINDOWS["after_from"], "ERROR", "ValueError: database unavailable request_id=after-api-start", "after-api-start"),
            json_line("2026-12-01T12:30:00Z", "ERROR", "ValueError: database unavailable request_id=after-api-mid", "after-api-mid"),
            json_line("2026-12-01T09:59:59Z", "ERROR", "IndexError: outside before window", "outside-before"),
            json_line("2026-12-01T13:01:00Z", "ERROR", "LookupError: outside after window", "outside-after"),
            json_line("not-a-timestamp", "ERROR", "TimeoutError: invalid timestamp", "invalid-timestamp"),
            json_line("2026-12-01T10:30:00Z", "INFO", "Informational message in before window", "info-only"),
            json_line("2026-12-01T10:15:00Z", "ERROR", UNCHANGED_MESSAGE, "unchanged-before"),
            json_line("2026-12-01T10:10:00Z", "ERROR", "TimeoutError: connection reset request_id=decreased-before-1", "decreased-before-1"),
            json_line("2026-12-01T10:20:00Z", "ERROR", "TimeoutError: connection reset request_id=decreased-before-2", "decreased-before-2"),
            json_line("2026-12-01T10:40:00Z", "ERROR", "TimeoutError: connection reset request_id=decreased-before-3", "decreased-before-3"),
        ],
        "worker.jsonl": [
            json_line("2026-12-01T10:30:00Z", "ERROR", "ValueError: database unavailable request_id=before-worker-mid", "before-worker-mid"),
            json_line(WINDOWS["after_from"], "ERROR", "ValueError: database unavailable request_id=after-worker-start", "after-worker-start"),
            json_line(WINDOWS["after_to"], "ERROR", "ValueError: database unavailable request_id=after-worker-end", "after-worker-end"),
            json_line(WINDOWS["after_from"], "ERROR", "RuntimeError: worker started request_id=worker-only", "after-only"),
            json_line("2026-12-01T12:45:00Z", "ERROR", UNCHANGED_MESSAGE, "unchanged-after"),
            json_line("2026-12-01T12:10:00Z", "ERROR", "TimeoutError: connection reset request_id=decreased-after-1", "decreased-after-1"),
        ],
    }
    for filename, lines in fixtures.items():
        (directory / filename).write_text("\n".join(lines) + "\n", encoding="utf-8")


def start_server(binary, fixtures_dir, state_dir, timeout):
    binary = binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError(f"logloom 可执行文件不存在或不可执行：{binary}")

    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(state_dir / "bookmarks.json")
    environment["LOGLOOM_SAVED_SEARCHES"] = str(state_dir / "saved-searches.json")
    output_path = state_dir / "server.log"
    with output_path.open("w", encoding="utf-8") as output:
        process = subprocess.Popen(
            [str(binary), "api.jsonl", "worker.jsonl", "--no-open"],
            cwd=fixtures_dir,
            env=environment,
            stdout=output,
            stderr=subprocess.STDOUT,
            text=True,
        )

    deadline = time.monotonic() + timeout
    url_pattern = re.compile(r"https?://127\.0\.0\.1:\d+(?:/[^\s]*)?")
    while time.monotonic() < deadline:
        if output_path.exists():
            output = output_path.read_text(encoding="utf-8", errors="replace")
            match = url_pattern.search(output)
            if match:
                parsed = urlsplit(match.group(0))
                base_url = urlunsplit((parsed.scheme, parsed.netloc, parsed.path.rstrip("/"), "", ""))
                return process, base_url
        if process.poll() is not None:
            break
        time.sleep(0.1)

    stop_server(process)
    output = output_path.read_text(encoding="utf-8", errors="replace") if output_path.exists() else ""
    raise RuntimeError("本地服务未能启动：\n" + output)


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def fetch_comparison(base_url, windows, timeout):
    url = f"{base_url}/api/error-window-compare?{urlencode(windows)}"
    try:
        with urlopen(url, timeout=timeout) as response:
            if response.status != 200:
                raise AssertionError(f"比较接口返回 HTTP {response.status}")
            return json.loads(response.read().decode("utf-8"))
    except URLError as error:
        raise RuntimeError(f"无法请求比较接口 {url}：{error}") from error


def entries_for(group, description):
    if not isinstance(group, dict):
        raise AssertionError(f"{description}：预期得到错误分组，实际为 {group!r}")
    entries = group.get("entries")
    if not isinstance(entries, list):
        raise AssertionError(f"{description}：分组没有提供原始记录 entries：{group!r}")
    if group.get("count") != len(entries):
        raise AssertionError(f"{description}：分组计数与序列化原始记录数不一致")
    return entries


def entry_locations(group, description):
    locations = set()
    for entry in entries_for(group, description):
        source = entry.get("source")
        line_number = entry.get("line_number")
        raw = entry.get("raw")
        if not isinstance(source, str) or not isinstance(line_number, int) or not isinstance(raw, str):
            raise AssertionError(f"{description}：原始记录缺少来源、行号或内容：{entry!r}")
        locations.add((Path(source).name, line_number))
    return locations


def find_row(payload, message, side):
    for row in payload.get("rows", []):
        group = row.get(side)
        if isinstance(group, dict) and message in group.get("message", ""):
            return row
    raise AssertionError(f"找不到{side}侧包含 {message!r} 的错误分组")


def assert_api_comparison(payload):
    if payload.get("source") is not None:
        raise AssertionError(f"unfiltered comparison should aggregate all sources: {payload.get('source')!r}")
    for side, from_key, to_key in (
        ("left_window", "before_from", "before_to"),
        ("right_window", "after_from", "after_to"),
    ):
        window = payload.get(side, {})
        if window.get("from") != WINDOWS[from_key] or window.get("to") != WINDOWS[to_key]:
            raise AssertionError(f"{side}侧没有返回请求的时间边界：{window!r}")

    expected_counts = {"added": 1, "removed": 1, "increased": 1, "decreased": 1, "unchanged": 1}
    counts = payload.get("counts", {})
    if {kind: counts.get(kind) for kind in expected_counts} != expected_counts:
        raise AssertionError(f"比较变化分类计数不符合预期：{counts!r}")
    if payload.get("left_total_errors") != 8 or payload.get("right_total_errors") != 7:
        raise AssertionError(
            "时段总数应只包含闭区间内带有效时间戳的错误日志；"
            f"实际左侧={payload.get('left_total_errors')!r}，右侧={payload.get('right_total_errors')!r}"
        )

    database_row = find_row(payload, "database unavailable", "left")
    if (database_row.get("kind"), database_row.get("left_count"), database_row.get("right_count")) != (
        "increased",
        3,
        4,
    ):
        raise AssertionError(f"数据库错误分组应从 3 次增加到 4 次：{database_row!r}")
    if entry_locations(database_row.get("left"), "before database group") != {
        ("api.jsonl", 1), ("api.jsonl", 2), ("worker.jsonl", 1)
    }:
        raise AssertionError("之前窗口的数据库错误分组缺少跨文件记录或包含起始边界的记录")
    if entry_locations(database_row.get("right"), "after database group") != {
        ("api.jsonl", 4), ("api.jsonl", 5), ("worker.jsonl", 2), ("worker.jsonl", 3)
    }:
        raise AssertionError("之后窗口的数据库错误分组缺少跨文件记录或包含边界的记录")

    added_row = find_row(payload, "worker started", "right")
    if (added_row.get("kind"), added_row.get("left_count"), added_row.get("right_count")) != ("added", 0, 1):
        raise AssertionError(f"仅出现在之后窗口的分组未标记为新增：{added_row!r}")
    if added_row.get("left") is not None or entry_locations(added_row.get("right"), "added group") != {
        ("worker.jsonl", 4)
    }:
        raise AssertionError("新增分组应保留一条右侧来源记录")

    removed_row = find_row(payload, "before boundary failed", "left")
    if (removed_row.get("kind"), removed_row.get("left_count"), removed_row.get("right_count")) != ("removed", 1, 0):
        raise AssertionError(f"仅出现在之前窗口的分组未标记为消失：{removed_row!r}")
    if removed_row.get("right") is not None or entry_locations(removed_row.get("left"), "removed group") != {
        ("api.jsonl", 3)
    }:
        raise AssertionError("消失分组应保留之前窗口结束边界上的原始记录")

    unchanged_row = find_row(payload, "request expired", "left")
    if (unchanged_row.get("kind"), unchanged_row.get("left_count"), unchanged_row.get("right_count")) != (
        "unchanged",
        1,
        1,
    ):
        raise AssertionError(f"次数未变化的分组未正确保留：{unchanged_row!r}")

    decreased_row = find_row(payload, "connection reset", "left")
    if (decreased_row.get("kind"), decreased_row.get("left_count"), decreased_row.get("right_count")) != (
        "decreased",
        3,
        1,
    ):
        raise AssertionError(f"连接重置错误分组应从 3 次减少到 1 次：{decreased_row!r}")
    if entry_locations(decreased_row.get("left"), "before decreased group") != {
        ("api.jsonl", 11), ("api.jsonl", 12), ("api.jsonl", 13)
    }:
        raise AssertionError("减少分组未保留左侧三条原始日志记录")
    if entry_locations(decreased_row.get("right"), "after decreased group") != {("worker.jsonl", 6)}:
        raise AssertionError("减少分组未保留右侧一条原始日志记录")

    serialized = json.dumps(payload, ensure_ascii=False)
    for excluded_marker in ("outside-before", "outside-after", "invalid-timestamp", "info-only"):
        if excluded_marker in serialized:
            raise AssertionError(f"不应计入的样例记录出现在比较结果中：{excluded_marker}")

    return database_row


def fill_window_inputs(page, windows):
    selector_keys = {
        "before_from": "#error-window-before-from",
        "before_to": "#error-window-before-to",
        "after_from": "#error-window-after-from",
        "after_to": "#error-window-after-to",
    }
    for key, selector in selector_keys.items():
        input_control = page.locator(selector)
        input_type = input_control.get_attribute("type")
        value = windows[key]
        if input_type == "datetime-local":
            value = value[:16]
        input_control.fill(value)


def assert_browser_entries(row, side, expected_locations, expected_markers):
    cards = row.locator(f'[data-error-window-entry-side="{side}"]')
    actual_locations = set()
    actual_raw = []
    for card in cards.all():
        location = card.locator(".error-window-entry-location").inner_text()
        raw = card.locator(".error-window-entry-raw").inner_text()
        actual_raw.append(raw)
        source = next((name for name in ("api.jsonl", "worker.jsonl") if name in location), None)
        line_match = re.search(r"第\s*(\d+)\s*行|line\s*(\d+)", location, re.IGNORECASE)
        if source is None or line_match is None:
            raise AssertionError(f"下钻位置缺少来源文件或行号：{location!r}")
        actual_locations.add((source, int(line_match.group(1) or line_match.group(2))))
    if actual_locations != expected_locations:
        raise AssertionError(f"{side}侧下钻位置应为 {expected_locations}，实际为 {actual_locations}")
    combined_raw = "\n".join(actual_raw)
    for marker in expected_markers:
        if marker not in combined_raw:
            raise AssertionError(f"{side}侧下钻原文缺少标记 {marker!r}")


def run_browser_smoke(base_url, screenshot, empty_screenshot, timeout):
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("缺少 Playwright Python 包，请先安装 playwright") from error

    screenshot.parent.mkdir(parents=True, exist_ok=True)
    empty_screenshot.parent.mkdir(parents=True, exist_ok=True)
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

            fill_window_inputs(page, WINDOWS)
            page.locator("#compare-error-windows-button").click()
            results = page.locator("#error-window-compare-results")
            database_row = results.locator('[data-error-window-row]').filter(has_text="database unavailable")
            expect(database_row).to_have_count(1)
            expect(database_row).to_contain_text("3")
            expect(database_row).to_contain_text("4")
            database_row.locator("[data-error-window-toggle]").click()
            assert_browser_entries(
                database_row,
                "left",
                {("api.jsonl", 1), ("api.jsonl", 2), ("worker.jsonl", 1)},
                {"before-api-start", "before-api-mid", "before-worker-mid"},
            )
            assert_browser_entries(
                database_row,
                "right",
                {("api.jsonl", 4), ("api.jsonl", 5), ("worker.jsonl", 2), ("worker.jsonl", 3)},
                {"after-api-start", "after-api-mid", "after-worker-start", "after-worker-end"},
            )
            added_row = results.locator('[data-error-window-row]').filter(has_text="worker started")
            expect(added_row).to_have_count(1)
            expect(added_row).to_contain_text("新增")
            expect(added_row).to_contain_text("0")
            expect(added_row).to_contain_text("1")
            added_row.locator("[data-error-window-toggle]").click()
            assert_browser_entries(added_row, "right", {("worker.jsonl", 4)}, {"worker-only"})
            decreased_row = results.locator('[data-error-window-row]').filter(has_text="connection reset")
            expect(decreased_row).to_have_count(1)
            expect(decreased_row).to_contain_text("减少")
            expect(decreased_row).to_contain_text("3")
            expect(decreased_row).to_contain_text("1")
            decreased_row.locator("[data-error-window-toggle]").click()
            assert_browser_entries(
                decreased_row,
                "left",
                {("api.jsonl", 11), ("api.jsonl", 12), ("api.jsonl", 13)},
                {"decreased-before-1", "decreased-before-2", "decreased-before-3"},
            )
            assert_browser_entries(
                decreased_row,
                "right",
                {("worker.jsonl", 6)},
                {"decreased-after-1"},
            )
            for label, count in (("新增", "1"), ("消失", "1"), ("增多", "1"), ("减少", "1"), ("未变化", "1")):
                badge = results.locator(".error-window-count").filter(has_text=label)
                expect(badge).to_have_count(1)
                expect(badge).to_have_text(re.compile(rf"^{count}{label}$"))
            page.screenshot(path=screenshot, full_page=True)

            empty_windows = {
                "before_from": "2026-12-20T10:00:00Z",
                "before_to": "2026-12-20T11:00:00Z",
                "after_from": "2026-12-20T12:00:00Z",
                "after_to": "2026-12-20T13:00:00Z",
            }
            fill_window_inputs(page, empty_windows)
            page.locator("#compare-error-windows-button").click()
            expect(page.locator("#error-window-compare-status")).to_contain_text(
                "两个时间段内都没有可比较的错误日志。"
            )
            expect(results.locator("[data-error-window-row]")).to_have_count(0)
            page.screenshot(path=empty_screenshot, full_page=True)

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    "浏览器检测到错误："
                    f"控制台={console_errors}，页面异常={page_errors}，HTTP 5xx={server_errors}"
                )
        except Exception:
            if page is not None:
                failure_screenshot = screenshot.with_name(f"{screenshot.stem}-failure{screenshot.suffix}")
                try:
                    page.screenshot(path=failure_screenshot, full_page=True)
                except Exception:
                    pass
            raise
        finally:
            browser.close()


def main():
    args = parse_args()
    empty_screenshot = args.empty_screenshot or args.screenshot.with_name(
        f"{args.screenshot.stem}-empty{args.screenshot.suffix}"
    )
    with tempfile.TemporaryDirectory(prefix="logloom-window-compare-smoke-") as temporary_directory:
        temporary_root = Path(temporary_directory)
        fixtures_dir = temporary_root / "fixtures"
        state_dir = temporary_root / "state"
        fixtures_dir.mkdir()
        state_dir.mkdir()
        write_fixtures(fixtures_dir)

        process = None
        try:
            process, base_url = start_server(args.binary, fixtures_dir, state_dir, args.timeout)
            payload = fetch_comparison(base_url, WINDOWS, args.timeout)
            assert_api_comparison(payload)
            if args.comparison_json:
                args.comparison_json.parent.mkdir(parents=True, exist_ok=True)
                args.comparison_json.write_text(
                    json.dumps(payload, ensure_ascii=False, indent=2) + "\n",
                    encoding="utf-8",
                )
            if args.launch:
                run_browser_smoke(base_url, args.screenshot, empty_screenshot, args.timeout)
        except Exception as error:
            print(f"错误日志时间段比较冒烟验证失败：{error}", file=sys.stderr)
            return 1
        finally:
            stop_server(process)

    if args.launch:
        print("冒烟验证通过：新增、消失、增多、减少、未变化、闭区间、过滤、双侧原文下钻和中文空状态均正确。")
        print(f"比较结果截图：{args.screenshot.resolve()}")
        print(f"中文空状态截图：{empty_screenshot.resolve()}")
        if args.comparison_json:
            print(f"API 比较输出：{args.comparison_json.resolve()}")
    else:
        print("冒烟验证通过：闭区间错误比较和 API 汇总均正确。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
