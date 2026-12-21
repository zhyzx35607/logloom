#!/usr/bin/env python3
"""使用随附样例验证真实命令行与浏览器中的错误频次结果。"""

from __future__ import annotations

import argparse
import math
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import parse_qs, urlsplit


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "examples/error_frequency/peaks.jsonl"
FIXTURE_SOURCE = "examples/error_frequency/peaks.jsonl"
EXPECTED_BUCKETS = {
    "1m": [
        ("2026-12-19T10:00:00Z", 3),
        ("2026-12-19T10:01:00Z", 1),
        ("2026-12-19T10:05:00Z", 2),
        ("2026-12-19T10:06:00Z", 1),
        ("2026-12-19T10:10:00Z", 1),
    ],
    "5m": [
        ("2026-12-19T10:00:00Z", 4),
        ("2026-12-19T10:05:00Z", 3),
        ("2026-12-19T10:10:00Z", 1),
    ],
}
EXPECTED_FIRST_LINES = {"1m": [1, 4, 6, 8, 9], "5m": [1, 6, 9]}
LOCAL_ADDRESS = re.compile(
    r"(?<![\w.])(?:https?://)?(?:127(?:\.\d{1,3}){3}|localhost|\[::1\]|::1)"
    r"(?::\d+)?(?![\w.])",
    re.IGNORECASE,
)


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--binary",
        type=Path,
        default=ROOT / "target/debug/logloom",
        help="已构建的 Logloom 可执行文件路径",
    )
    parser.add_argument(
        "--artifact-dir",
        type=Path,
        default=ROOT / "target/smoke/logloom-error-frequency",
        help="截图、smoke.log 与脱敏后的完整 server.log 输出目录",
    )
    parser.add_argument("--timeout", type=float, default=30.0, help="每项操作的超时秒数")
    arguments = parser.parse_args()
    if not math.isfinite(arguments.timeout) or arguments.timeout <= 0:
        parser.error("--timeout 必须为有限的正数")
    return arguments


def timestamp_seconds(value: str) -> float:
    try:
        return float(value)
    except ValueError:
        return datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp()


def utc_timestamp(value: float) -> str:
    return datetime.fromtimestamp(value, timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def redact(text: str) -> str:
    return LOCAL_ADDRESS.sub("<本地地址>", text.replace(str(ROOT), "<工作区>"))


def record(messages: list[str], text: str) -> None:
    rendered = redact(text)
    if not rendered.endswith("\n"):
        rendered += "\n"
    messages.append(rendered)
    print(rendered, end="", flush=True)


def verify_cli(binary: Path, environment: dict[str, str], timeout: float, messages: list[str]) -> None:
    for granularity, expected in EXPECTED_BUCKETS.items():
        command = [str(binary), "peaks", "--granularity", granularity, FIXTURE_SOURCE]
        record(messages, f"实际 CLI 命令：{shlex.join(command)}")
        try:
            result = subprocess.run(
                command,
                cwd=ROOT,
                env=environment,
                capture_output=True,
                text=True,
                encoding="utf-8",
                errors="replace",
                timeout=timeout,
                check=False,
            )
        except subprocess.TimeoutExpired as error:
            for label, output in (("stdout", error.stdout), ("stderr", error.stderr)):
                record(messages, f"--- CLI {label}（超时前完整输出）---")
                record(messages, output.decode("utf-8", errors="replace") if isinstance(output, bytes) else output or "")
            raise RuntimeError(f"{granularity} CLI 运行超过 {timeout:g} 秒，进程已结束并回收") from error
        record(messages, "--- CLI stdout（完整输出）---")
        record(messages, result.stdout)
        record(messages, "--- CLI stderr（完整输出）---")
        record(messages, result.stderr)
        record(messages, f"CLI 退出码：{result.returncode}")
        if result.returncode != 0:
            raise AssertionError(f"{granularity} CLI 退出码应为 0，实际为 {result.returncode}")
        for heading in (
            "错误记录总数：10",
            "有效时间错误记录：8",
            "无有效时间错误记录：2",
            "统计时区：UTC",
            f"错误高峰（{granularity}）：",
        ):
            if heading not in result.stdout.splitlines():
                raise AssertionError(f"{granularity} CLI 缺少统计行：{heading}")
        actual = [
            (match[0], int(match[1]), match[2], int(match[3]))
            for match in re.findall(
                r"^(\S+) \| (\d+) 条 \| 首条来源：(.+):(\d+)$", result.stdout, re.MULTILINE
            )
        ]
        chronological_rows = [
            (start, count, FIXTURE_SOURCE, line_number)
            for (start, count), line_number in zip(expected, EXPECTED_FIRST_LINES[granularity])
        ]
        expected_rows = sorted(chronological_rows, key=lambda row: (-row[1], timestamp_seconds(row[0])))
        if actual != expected_rows:
            raise AssertionError(f"{granularity} CLI 桶或来源行号错误：{actual!r}，预期 {expected_rows!r}")
        width = 60 if granularity == "1m" else 300
        expected_intervals = [
            f"  时间区间：[{start}, {utc_timestamp(timestamp_seconds(start) + width)})"
            for start, _, _, _ in expected_rows
        ]
        actual_intervals = [line for line in result.stdout.splitlines() if line.startswith("  时间区间：")]
        if actual_intervals != expected_intervals:
            raise AssertionError(f"{granularity} CLI UTC 半开区间错误：{actual_intervals!r}")
        if granularity == "1m" and sum(count == max(count for _, count in expected) for _, count in expected) != 1:
            raise AssertionError("1m 样例应有唯一错误峰值桶")
        record(messages, f"通过：{granularity} 正式 CLI 的计数、非空桶、UTC 半开区间和首条来源行号。")


def wait_for_server(process: subprocess.Popen[bytes], server_log_path: Path, timeout: float) -> str:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        log_text = server_log_path.read_text(encoding="utf-8", errors="replace")
        match = re.search(r"https?://127\.0\.0\.1:\d+", log_text)
        if match:
            return match.group(0)
        if process.poll() is not None:
            raise RuntimeError(f"Logloom 服务就绪前退出，退出码 {process.returncode}；完整输出见 server.log")
        time.sleep(0.1)
    raise TimeoutError(f"Logloom 服务未在 {timeout:g} 秒内就绪；完整输出见 server.log")


def stop_server(process: subprocess.Popen[bytes], messages: list[str]) -> None:
    if process.poll() is not None:
        record(messages, f"清理：服务已退出并回收，退出码 {process.wait()}。")
        return
    record(messages, "清理：向真实 Logloom 服务发送 terminate。")
    process.terminate()
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        record(messages, "清理：服务未及时退出，执行 kill 并等待回收。")
        process.kill()
        process.wait(timeout=5)
        record(messages, f"清理：服务已强制结束并回收，退出码 {process.returncode}。")
        raise RuntimeError("服务未响应 terminate，不能视为正常清理")
    record(messages, f"清理：服务已退出并回收，退出码 {process.returncode}。")


def bucket_selector(start: str) -> str:
    return f'.error-frequency-bucket[data-start="{int(timestamp_seconds(start))}"]'


def verify_bucket_data(
    page, granularity: str, messages: list[str], expected: list[tuple[str, int]] | None = None
) -> None:
    from playwright.sync_api import expect

    expected = EXPECTED_BUCKETS[granularity] if expected is None else expected
    buckets = page.locator(".error-frequency-bucket")
    expect(buckets).to_have_count(len(expected))
    for index, (start, count) in enumerate(expected):
        expect(buckets.nth(index)).to_have_attribute("data-start", str(int(timestamp_seconds(start))))
        expect(buckets.nth(index)).to_have_attribute("data-count", str(count))
    rows = buckets.evaluate_all(
        "items => items.map(item => ({start: item.dataset.start, count: item.dataset.count}))"
    )
    actual = [(utc_timestamp(float(row["start"])), int(row["count"])) for row in rows]
    if actual != expected:
        raise AssertionError(f"{granularity} 网页桶错误：{actual!r}，预期 {expected!r}")
    expect(page.locator(bucket_selector("2026-12-19T10:02:00Z"))).to_have_count(0)
    record(messages, f"通过：{granularity} 网页非空桶 {actual!r}；10:02 的 INFO 不形成错误桶。")


def assert_bucket_results(
    page, expected_lines: list[int], fixture_lines: list[str], messages: list[str]
) -> None:
    from playwright.sync_api import expect

    cards = page.locator("#results-list .log-card")
    expect(page.locator("#results-list")).to_have_attribute("aria-busy", "false")
    expect(cards).to_have_count(len(expected_lines))
    actual_lines = []
    for index, expected_line in enumerate(expected_lines):
        card = cards.nth(index)
        expect(card.locator(".log-source")).to_have_text(FIXTURE_SOURCE)
        expect(card.locator(".log-line")).to_have_text(f"#{expected_line}")
        line_number = int(card.locator(".log-line").inner_text().removeprefix("#"))
        actual_lines.append(line_number)
        if card.locator(".log-row").get_attribute("aria-expanded") != "true":
            card.locator(".expand-hint").click()
        expect(card.locator(".result-context-line.is-match .result-context-raw")).to_have_text(
            fixture_lines[line_number - 1]
        )
    if actual_lines != expected_lines:
        raise AssertionError(f"点击时间桶后来源行号错误：{actual_lines}，预期 {expected_lines}")
    record(messages, f"通过：点击时间桶后逐条核对来源 {FIXTURE_SOURCE}、原始行号 {actual_lines} 和完整原文。")


def chromium_executable(playwright) -> Path:
    configured = os.environ.get("PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH")
    if configured:
        executable = Path(configured).expanduser().resolve()
        if executable.is_file() and os.access(executable, os.X_OK):
            return executable
        raise RuntimeError("PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH 必须指向已有且可执行的 Chromium 浏览器")
    candidates = [Path(playwright.chromium.executable_path)]
    caches = [Path.home() / ".cache/ms-playwright"]
    configured_cache = os.environ.get("PLAYWRIGHT_BROWSERS_PATH")
    if configured_cache and configured_cache != "0":
        caches.insert(0, Path(configured_cache).expanduser())
    for cache in caches:
        for pattern in ("chromium-*/chrome-linux64/chrome", "chromium-*/chrome-linux/chrome"):
            candidates.extend(sorted(cache.glob(pattern), reverse=True))
    for executable in candidates:
        if executable.is_file() and os.access(executable, os.X_OK):
            return executable
    for name in ("google-chrome", "chromium"):
        executable = shutil.which(name)
        if executable:
            return Path(executable)
    raise RuntimeError(
        "未找到已有 Chromium；请复用 Playwright 浏览器缓存，或设置 "
        "PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH，或提供 google-chrome/chromium。本脚本不会下载浏览器。"
    )


def response_matches(response, expected: dict[str, str], *, path: str | None = None) -> bool:
    url = urlsplit(response.url)
    if path is not None and url.path != path:
        return False
    if not url.path.startswith("/api/"):
        return False
    params = parse_qs(url.query)
    for name, value in expected.items():
        actual = params.get(name, [])
        if len(actual) != 1:
            return False
        if name in ("from", "to"):
            try:
                if timestamp_seconds(actual[0]) != timestamp_seconds(value):
                    return False
            except (OverflowError, ValueError):
                return False
        elif actual[0] != value:
            return False
    return True


def select_granularity(page, granularity: str, messages: list[str]) -> None:
    with page.expect_response(
        lambda response: response_matches(response, {"granularity": granularity})
    ) as pending:
        page.locator("#error-frequency-granularity").select_option(granularity)
    response = pending.value
    response.finished()
    if not response.ok:
        raise AssertionError(f"错误频次接口返回 HTTP {response.status}：{response.url}")
    record(messages, f"真实浏览器读取错误频次接口：{response.url}")
    verify_bucket_data(page, granularity, messages)


def verify_preserved_filters(page, artifacts: Path, fixture_lines: list[str], messages: list[str]) -> None:
    from playwright.sync_api import expect

    filters = {
        "q": "timeout",
        "level": "ERROR",
        "source": FIXTURE_SOURCE,
        "field": "message",
        "value": "boundary",
        "from": "2026-12-19T10:05:15Z",
        "to": "2026-12-19T10:06:30Z",
    }
    with page.expect_response(
        lambda response: response_matches(response, filters, path="/api/search")
    ) as pending_search, page.expect_response(
        lambda response: response_matches(response, {**filters, "granularity": "5m"})
    ) as pending_frequency:
        page.locator("#query-input").fill(filters["q"])
        page.locator("#level-filter").select_option(filters["level"])
        page.locator("#source-filter").select_option(filters["source"])
        page.locator("#field-filter").fill(filters["field"])
        page.locator("#value-filter").fill(filters["value"])
        page.locator("#from-filter").fill("2026-12-19T10:05:15")
        page.locator("#to-filter").fill("2026-12-19T10:06:30")
        page.locator("#query-input").press("Enter")
    for response in (pending_search.value, pending_frequency.value):
        response.finished()
        if not response.ok:
            raise AssertionError(f"带筛选的真实接口返回 HTTP {response.status}：{response.url}")
        record(messages, f"真实浏览器筛选请求：{response.url}")
    page.wait_for_load_state("networkidle")
    verify_bucket_data(page, "5m", messages, [("2026-12-19T10:05:00Z", 1)])
    with page.expect_response(
        lambda response: response_matches(response, filters, path="/api/search")
    ) as pending:
        page.locator(bucket_selector("2026-12-19T10:05:00Z")).click()
    response = pending.value
    response.finished()
    if not response.ok:
        raise AssertionError(f"点击已筛选时间桶后返回 HTTP {response.status}：{response.url}")
    record(messages, f"真实浏览器点击筛选桶后的请求：{response.url}")
    assert_bucket_results(page, [8], fixture_lines, messages)
    for selector, name in (
        ("#query-input", "q"),
        ("#level-filter", "level"),
        ("#source-filter", "source"),
        ("#field-filter", "field"),
        ("#value-filter", "value"),
    ):
        expect(page.locator(selector)).to_have_value(filters[name])
    for selector, name in (("#from-filter", "from"), ("#to-filter", "to")):
        actual = datetime.fromisoformat(page.locator(selector).input_value()).replace(tzinfo=timezone.utc)
        if actual.timestamp() != timestamp_seconds(filters[name]):
            raise AssertionError(f"点击时间桶扩大了已有 {name} 范围：{actual.isoformat()}")
    page.screenshot(path=str(artifacts / "error-frequency-filtered.png"), full_page=True, animations="disabled")
    record(messages, "通过：统计与点击均沿用关键词、级别、来源、字段和值；时间范围与原范围求交，不引入第 6 行。")


def run_browser(base_url: str, artifacts: Path, timeout: float, messages: list[str]) -> None:
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError(
            "缺少 Python Playwright；请先在当前 Python 环境安装 playwright。浏览器仅复用本地已有 Chromium。"
        ) from error

    console_errors: list[str] = []
    page_errors: list[str] = []
    server_errors: list[str] = []
    fixture_lines = FIXTURE.read_text(encoding="utf-8").splitlines()
    with sync_playwright() as playwright:
        executable = chromium_executable(playwright)
        record(messages, f"浏览器：复用已有 Chromium（{executable.name}），不安装、不下载。")
        try:
            browser = playwright.chromium.launch(
                headless=True, executable_path=str(executable), args=["--no-sandbox"]
            )
        except Exception as error:
            raise RuntimeError(f"无法启动已有 Chromium；请检查浏览器及其系统运行依赖：{error}") from error
        context = None
        page = None
        try:
            context = browser.new_context(viewport={"width": 1440, "height": 1100}, timezone_id="UTC")
            page = context.new_page()
            page.set_default_timeout(timeout * 1000)
            page.set_default_navigation_timeout(timeout * 1000)
            page.on(
                "console",
                lambda message: console_errors.append(f"{message.text} ({message.location})")
                if message.type == "error"
                else None,
            )
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on(
                "response",
                lambda response: server_errors.append(f"HTTP {response.status}: {response.url}")
                if response.status >= 500
                else None,
            )
            page.goto(base_url, wait_until="networkidle")
            granularity_control = page.locator("#error-frequency-granularity")
            expect(granularity_control).to_be_visible()

            select_granularity(page, "1m", messages)
            page.screenshot(
                path=str(artifacts / "error-frequency-1m.png"), full_page=True, animations="disabled"
            )

            page.locator(bucket_selector("2026-12-19T10:05:00Z")).click()
            assert_bucket_results(page, [6, 7], fixture_lines, messages)
            page.screenshot(
                path=str(artifacts / "error-frequency-1m-selected.png"),
                full_page=True,
                animations="disabled",
            )

            page.locator("#reset-button").click()
            select_granularity(page, "5m", messages)
            page.screenshot(
                path=str(artifacts / "error-frequency-5m.png"), full_page=True, animations="disabled"
            )

            page.locator(bucket_selector("2026-12-19T10:05:00Z")).click()
            assert_bucket_results(page, [6, 7, 8], fixture_lines, messages)
            page.screenshot(
                path=str(artifacts / "error-frequency-5m-selected.png"),
                full_page=True,
                animations="disabled",
            )
            for granularity, start, expected_lines in (
                ("1m", "2026-12-19T10:00:00Z", [1, 2, 3]),
                ("1m", "2026-12-19T10:01:00Z", [4]),
                ("5m", "2026-12-19T10:00:00Z", [1, 2, 3, 4]),
                ("5m", "2026-12-19T10:10:00Z", [9]),
            ):
                page.locator("#reset-button").click()
                select_granularity(page, granularity, messages)
                page.locator(bucket_selector(start)).click()
                assert_bucket_results(page, expected_lines, fixture_lines, messages)
            record(messages, "通过：分钟与五分钟边界不串桶，5 分钟 10:00 桶的结果排除 INFO 第 5 行。")

            page.locator("#reset-button").click()
            select_granularity(page, "5m", messages)
            verify_preserved_filters(page, artifacts, fixture_lines, messages)
        except Exception:
            if page is not None and not page.is_closed():
                try:
                    page.screenshot(
                        path=str(artifacts / "error-frequency-failure.png"),
                        full_page=True,
                        animations="disabled",
                    )
                except Exception as error:
                    record(messages, f"失败截图未能保存：{error}")
            raise
        finally:
            try:
                if context is not None:
                    context.close()
            finally:
                browser.close()
                if browser.is_connected():
                    raise RuntimeError("Chromium 浏览器未能关闭")
                record(messages, "清理：浏览器上下文及 Chromium 已关闭。")
                record(
                    messages,
                    f"浏览器检查：console.error={len(console_errors)}，pageerror={len(page_errors)}，"
                    f"HTTP 5xx={len(server_errors)}。",
                )
                for error in console_errors + page_errors + server_errors:
                    record(messages, error)
    if console_errors or page_errors or server_errors:
        raise AssertionError("浏览器存在 console.error、pageerror 或 HTTP 5xx，详见完整 smoke.log")
    record(messages, "通过：真实 Chromium 的 console.error、pageerror 和 HTTP 5xx 均为零。")


def main() -> int:
    arguments = parse_args()
    binary = arguments.binary.resolve()
    artifacts = arguments.artifact_dir.resolve()
    artifacts.mkdir(parents=True, exist_ok=True)
    messages: list[str] = []
    result = 1
    with tempfile.TemporaryDirectory(prefix="logloom-error-frequency-", dir=os.environ.get("TMPDIR")) as temporary:
        temporary_directory = Path(temporary)
        server_log_path = temporary_directory / "server.log"
        environment = os.environ.copy()
        environment["LOGLOOM_BOOKMARKS"] = str(temporary_directory / "bookmarks.json")
        environment["LOGLOOM_SAVED_SEARCHES"] = str(temporary_directory / "saved-searches.json")
        process = None
        try:
            if not binary.is_file() or not os.access(binary, os.X_OK):
                raise FileNotFoundError(
                    f"找不到可执行的 Logloom：{binary}；请先运行 cargo build --locked，或用 --binary 指定。"
                )
            if not FIXTURE.is_file():
                raise FileNotFoundError(f"找不到错误频次样例：{FIXTURE}")
            record(messages, "错误频次真实 CLI + 服务 + Chromium 冒烟验证；所有时间均为 UTC。")
            record(messages, "书签、已保存搜索与原始服务日志均隔离在系统临时目录，不写入证据目录。")
            verify_cli(binary, environment, arguments.timeout, messages)
            command = [str(binary), FIXTURE_SOURCE, "--no-open"]
            record(messages, f"实际服务命令：{shlex.join(command)}")
            with server_log_path.open("wb") as server_log:
                process = subprocess.Popen(
                    command,
                    cwd=ROOT,
                    env=environment,
                    stdout=server_log,
                    stderr=subprocess.STDOUT,
                )
            base_url = wait_for_server(process, server_log_path, arguments.timeout)
            record(messages, f"真实服务已就绪：{base_url}")
            run_browser(base_url, artifacts, arguments.timeout, messages)
            if process.poll() is not None:
                raise RuntimeError(f"浏览器验证结束时服务意外退出，退出码 {process.returncode}")
            result = 0
        except (Exception, KeyboardInterrupt) as error:
            result = 130 if isinstance(error, KeyboardInterrupt) else 1
            record(messages, f"失败：{type(error).__name__}: {error}")
        finally:
            if process is not None:
                try:
                    stop_server(process, messages)
                except Exception as error:
                    result = 1
                    record(messages, f"服务清理失败：{error}")
            else:
                record(messages, "清理：服务尚未启动，无服务进程遗留。")
            server_output = (
                server_log_path.read_text(encoding="utf-8", errors="replace")
                if server_log_path.exists()
                else ""
            )
            (artifacts / "server.log").write_text(redact(server_output), encoding="utf-8")
            record(messages, "完整服务输出已保存到 server.log，仅替换本地地址和绝对工作区路径。")
            if result == 0:
                record(messages, "全部断言完成：1m/5m 非空错误桶、UTC 半开区间、过滤保留、原文与来源行号均正确，清理完成。")
            record(messages, f"最终退出码：{result}；证据目录：{artifacts}")
            (artifacts / "smoke.log").write_text("".join(messages), encoding="utf-8")
    return result


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, ValueError) as error:
        print(redact(f"失败：{error}"), file=sys.stderr)
        raise SystemExit(1) from error
