#!/usr/bin/env python3
"""Build and exercise the offline HTML request-trace export end to end."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from urllib.parse import unquote, urlsplit


ROOT = Path(__file__).resolve().parents[1]
REQUEST_ID = "req-html-offline-100"
STACK_MESSAGE = (
    "Traceback (most recent call last):\n"
    '  File "worker.py", line 9, in run\n'
    '    raise ValueError("拒绝 & <tag>")\n'
    "ValueError: STACK_FRAME_MARKER"
)
SPECIAL_MESSAGE = '中文记录 <script>window.__htmlSmokePwned = true</script> & "quoted" \'single\''


def run(command: list[str], description: str) -> subprocess.CompletedProcess[str]:
    try:
        result = subprocess.run(
            command,
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise RuntimeError(f"无法运行{description}：{error}") from error
    if result.returncode != 0:
        raise RuntimeError(
            f"{description}失败（退出码 {result.returncode}）：\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result


def build_binary() -> Path:
    run(["cargo", "build", "--locked", "--bin", "logloom"], "cargo build")

    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    if not target_dir.is_absolute():
        target_dir = ROOT / target_dir
    binary_name = "logloom.exe" if os.name == "nt" else "logloom"
    binary = target_dir / "debug" / binary_name
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise RuntimeError(f"cargo build 已成功，但找不到可执行文件：{binary}")
    return binary.resolve()


def write_logs(directory: Path) -> tuple[Path, Path, list[str], list[str]]:
    api_path = directory / "api.jsonl"
    worker_path = directory / "worker.log"
    api_records = [
        {
            "timestamp": "2026-12-18T10:00:00Z",
            "level": "DEBUG",
            "request_id": "unrelated-request",
            "message": "unrelated API record",
        },
        {
            "timestamp": "2026-12-18T10:00:03Z",
            "level": "INFO",
            "request_id": REQUEST_ID,
            "message": SPECIAL_MESSAGE,
        },
        {
            "timestamp": "2026-12-18T10:00:04Z",
            "level": "ERROR",
            "request_id": REQUEST_ID,
            "message": "API 请求失败，worker 堆栈如下",
        },
    ]
    worker_records = [
        {
            "timestamp": "2026-12-18T10:00:01Z",
            "level": "INFO",
            "request_id": "unrelated-request",
            "message": "unrelated worker record",
        },
        {
            "timestamp": "2026-12-18T10:00:02Z",
            "level": "WARN",
            "request_id": REQUEST_ID,
            "message": "worker-unique 中文处理完成",
        },
        {
            "level": "INFO",
            "request_id": REQUEST_ID,
            "message": "无时间记录 undated-unique",
        },
    ]
    api_lines = [
        json.dumps(record, ensure_ascii=False, separators=(",", ":"))
        for record in api_records
    ] + STACK_MESSAGE.splitlines()
    worker_lines = [
        json.dumps(record, ensure_ascii=False, separators=(",", ":"))
        for record in worker_records
    ]
    api_path.write_text("\n".join(api_lines) + "\n", encoding="utf-8")
    worker_path.write_text("\n".join(worker_lines) + "\n", encoding="utf-8")
    return api_path, worker_path, api_lines, worker_lines


def visible_count(page) -> int:
    return page.locator(".request-event:not([hidden])").count()


def check_report_in_browser(
    report_path: Path,
    api_path: Path,
    worker_path: Path,
    api_lines: list[str],
    worker_lines: list[str],
) -> None:
    try:
        from playwright.sync_api import sync_playwright
    except ImportError as error:
        raise RuntimeError(
            "缺少 Playwright Python 包；请安装 `playwright`，并预先准备 Chromium 浏览器。"
        ) from error

    requested_urls: list[str] = []
    with sync_playwright() as playwright:
        try:
            browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        except Exception as error:
            raise RuntimeError(
                "Playwright Chromium 不可用；请安装 Playwright Python 包及其 Chromium 浏览器，"
                "然后重新运行本脚本（脚本不会自动下载浏览器）。"
            ) from error

        try:
            context = browser.new_context(viewport={"width": 1280, "height": 900})
            context.set_offline(True)
            page = context.new_page()
            page.on("request", lambda request: requested_urls.append(request.url))
            page.goto(report_path.as_uri(), wait_until="load")

            if page.title() != "请求轨迹离线报告":
                raise AssertionError(f"报告标题错误：{page.title()!r}")
            if page.locator(".request-event").count() != 4:
                raise AssertionError("报告应包含 3 条有时间记录和 1 条无时间记录")
            if page.locator("#dated-events .section-count").inner_text() != "3 条":
                raise AssertionError("有时间记录数不正确")
            if page.locator("#undated-events .section-count").inner_text() != "1 条":
                raise AssertionError("无时间记录数不正确")

            observed_locations = set()
            for card in page.locator(".request-event").all():
                source = card.locator(".event-source").text_content()
                line = card.locator(".event-line").text_content()
                observed_locations.add((source, line))
                if source not in {"api.jsonl", "worker.log"}:
                    raise AssertionError(f"来源未裁剪为文件名：{source!r}")
            expected_locations = {
                ("api.jsonl", "第 2 行"),
                ("api.jsonl", "第 3 行"),
                ("worker.log", "第 2 行"),
                ("worker.log", "第 3 行"),
            }
            if observed_locations != expected_locations:
                raise AssertionError(f"来源或原始行号不正确：{observed_locations!r}")

            special_card = page.locator(".request-event").filter(has_text="window.__htmlSmokePwned")
            if special_card.count() != 1:
                raise AssertionError("HTML 特殊字符记录未完整呈现")
            if special_card.locator(".event-message").text_content() != SPECIAL_MESSAGE:
                raise AssertionError("HTML 特殊字符或中文消息发生变化")
            if page.locator("script").count() != 1 or page.evaluate(
                "() => window.__htmlSmokePwned === true"
            ):
                raise AssertionError("HTML 特殊字符被当作可执行标记")
            details = special_card.locator("details")
            raw_record = special_card.locator(".event-raw")
            if details.get_attribute("open") is not None or raw_record.is_visible():
                raise AssertionError("原始记录默认应处于折叠状态")
            details.locator("summary").click()
            if details.get_attribute("open") is None or not raw_record.is_visible():
                raise AssertionError("点击摘要后未展开原始记录")
            if raw_record.text_content() != api_lines[1]:
                raise AssertionError("特殊字符记录未保留完整原始 JSON 行")
            details.locator("summary").click()
            if details.get_attribute("open") is not None or raw_record.is_visible():
                raise AssertionError("再次点击摘要后未折叠原始记录")

            stack_card = page.locator(".request-event").filter(has_text="STACK_FRAME_MARKER")
            if stack_card.count() != 1:
                raise AssertionError("多行堆栈记录未找到")
            if stack_card.locator(".event-message").text_content() != "API 请求失败，worker 堆栈如下":
                raise AssertionError("错误标题未保留")
            if stack_card.locator(".event-raw").text_content() != api_lines[2]:
                raise AssertionError("错误记录未保留完整原始 JSON 行")
            stack_details = stack_card.locator(".event-stacktrace")
            stack_raw = stack_details.locator(".stacktrace-raw")
            if "原始行 4–7" not in stack_details.locator("summary").text_content():
                raise AssertionError("堆栈原始行号不正确")
            if stack_details.get_attribute("open") is not None or stack_raw.is_visible():
                raise AssertionError("完整错误堆栈默认应处于折叠状态")
            stack_details.locator("summary").click()
            if stack_details.get_attribute("open") is None or not stack_raw.is_visible():
                raise AssertionError("点击摘要后未展开完整错误堆栈")
            if stack_raw.text_content() != STACK_MESSAGE:
                raise AssertionError("多行堆栈内容不完整或顺序错误")
            if page.locator("#undated-events .event-raw").text_content() != worker_lines[2]:
                raise AssertionError("无时间记录或其原始行内容未保留")

            search = page.locator("#request-search")
            search.fill("STACK_FRAME_MARKER")
            if visible_count(page) != 1:
                raise AssertionError("文本搜索未精确筛选堆栈事件")
            if "显示 1 / 4 条" not in page.locator("#visible-count").text_content():
                raise AssertionError("搜索后的可见记录计数不正确")

            search.fill("")
            page.locator("#source-filter").select_option(label="worker.log")
            if visible_count(page) != 2:
                raise AssertionError("来源筛选未筛出 worker.log 的两条记录")
            search.fill("worker-unique")
            if visible_count(page) != 1:
                raise AssertionError("文本搜索与来源筛选未能组合使用")

            search.fill("")
            page.locator("#source-filter").select_option(label="api.jsonl")
            if visible_count(page) != 2:
                raise AssertionError("来源筛选未筛出 api.jsonl 的两条记录")
            page.locator("#source-filter").select_option(label="")
            if visible_count(page) != 4:
                raise AssertionError("清除筛选后未恢复全部记录")
        finally:
            browser.close()

    unexpected_requests = []
    for url in requested_urls:
        parsed = urlsplit(url)
        is_report_file = (
            parsed.scheme == "file"
            and Path(unquote(parsed.path)).resolve() == report_path.resolve()
        )
        if not is_report_file and parsed.scheme not in {"about", "blob", "data"}:
            unexpected_requests.append(url)
    if unexpected_requests:
        raise AssertionError(f"离线报告发出了外部资源请求：{unexpected_requests!r}")


def main() -> int:
    binary = build_binary()
    with tempfile.TemporaryDirectory(prefix="logloom-request-trace-html-") as temporary_dir:
        directory = Path(temporary_dir)
        api_path, worker_path, api_lines, worker_lines = write_logs(directory)
        report_path = directory / "request-trace.html"
        original_bytes = {
            api_path: api_path.read_bytes(),
            worker_path: worker_path.read_bytes(),
        }

        run(
            [
                str(binary),
                "trace",
                "--request-id",
                REQUEST_ID,
                "--html",
                str(report_path),
                str(api_path),
                str(worker_path),
            ],
            "logloom HTML 请求轨迹导出",
        )
        if not report_path.is_file():
            raise AssertionError(f"HTML 导出文件未生成：{report_path}")
        report_html = report_path.read_text(encoding="utf-8")
        if str(directory) in report_html:
            raise AssertionError("HTML 报告泄露了临时目录绝对路径")
        for source in ("api.jsonl", "worker.log"):
            if source not in report_html:
                raise AssertionError(f"HTML 报告缺少来源文件名：{source}")
        if any(path.read_bytes() != original_bytes[path] for path in original_bytes):
            raise AssertionError("HTML 导出修改了输入日志文件")

        check_report_in_browser(report_path, api_path, worker_path, api_lines, worker_lines)

        if any(path.read_bytes() != original_bytes[path] for path in original_bytes):
            raise AssertionError("浏览器验证后输入日志文件发生变化")

    print("request-trace HTML smoke check passed: export, offline DOM, search, source filter and input preservation")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, RuntimeError) as error:
        print(f"request-trace HTML smoke check failed: {error}", file=sys.stderr)
        raise SystemExit(1)
