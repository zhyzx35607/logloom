#!/usr/bin/env python3
"""用 Chromium 验证请求时间线演示及日志导入回归。"""

import argparse
import json
import os
import queue
import re
import subprocess
import sys
import threading
import time
import uuid
from pathlib import Path
from urllib.parse import urlsplit, urlunsplit
from urllib.request import Request, urlopen

ROOT = Path(__file__).resolve().parents[1]
DEMO_LOGS = [Path("examples/request_timeline") / name for name in ("gateway.jsonl", "orders.log", "payments.jsonl")]


class ChineseHelpFormatter(argparse.HelpFormatter):
    def _format_usage(self, usage, actions, groups, prefix=None):
        formatted = super()._format_usage(usage, actions, groups, prefix)
        return formatted.replace("usage: ", "用法：", 1)


def parse_args():
    parser = argparse.ArgumentParser(
        description=__doc__,
        add_help=False,
        formatter_class=ChineseHelpFormatter,
    )
    parser._optionals.title = "选项"
    parser.add_argument("-h", "--help", action="help", help="显示此帮助")
    parser.add_argument(
        "--binary",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_BINARY", "target/release/logloom")),
        help="未设置 LOGLOOM_BASE_URL 时启动的 logloom 二进制文件",
    )
    parser.add_argument(
        "--log",
        type=Path,
        action="append",
        default=[],
        help="载入指定日志而非内置演示，并只运行导入检查；可重复指定",
    )
    parser.add_argument(
        "--preloaded-journey",
        action="store_true",
        help="验证服务器启动时从两个日志文件载入的请求与追踪时间线",
    )
    parser.add_argument(
        "--base-url",
        default=os.environ.get("LOGLOOM_BASE_URL"),
        help="复用已运行的服务器（也可通过 LOGLOOM_BASE_URL 设置）",
    )
    parser.add_argument(
        "--screenshot-dir",
        type=Path,
        default=Path(os.environ.get("LOGLOOM_SCREENSHOT_DIR", ".browser-smoke")),
        help="浏览器截图输出目录",
    )
    parser.add_argument("--timeout", type=float, default=20.0, help="浏览器等待超时秒数")
    return parser.parse_args()


def server_root(value):
    parsed = urlsplit(value)
    if parsed.scheme not in {"http", "https"} or not parsed.netloc:
        raise ValueError(f"服务器地址无效：{value}")
    path = parsed.path.rstrip("/")
    return urlunsplit((parsed.scheme, parsed.netloc, path, "", ""))


def start_server(binary, logs, timeout):
    binary = binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError(f"找不到可执行的 logloom 二进制文件：{binary}")
    paths = [log.resolve() for log in logs] or DEMO_LOGS
    for log in paths:
        if not (ROOT / log).is_file():
            raise FileNotFoundError(f"日志文件不存在：{log}")

    process = subprocess.Popen(
        [str(binary), *paths, "--no-open"],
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
                return process, server_root(match.group(0))
        except queue.Empty:
            if process.poll() is not None:
                break
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)
    raise RuntimeError("工作台未能启动：\n" + "\n".join(startup_lines))


def import_log(base_url, name, lines):
    body = json.dumps({"name": name, "content": "\n".join(lines) + "\n"}).encode()
    request = Request(
        f"{base_url}/api/import",
        data=body,
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urlopen(request, timeout=10) as response:
        result = json.loads(response.read().decode("utf-8"))
    if result.get("count") != len(lines):
        raise AssertionError(f"导入了 {result.get('count')} 行日志，应为 {len(lines)} 行")
    return result["source"]


def seed_logs(base_url):
    request_id = f"browser-smoke-{uuid.uuid4().hex[:12]}"
    api_lines = [
        json.dumps(
            {
                "timestamp": "2026-12-12T10:00:01Z",
                "level": "INFO",
                "request_id": request_id,
                "msg": f"FIRST_EVENT_MARKER {request_id}",
            }
        ),
        json.dumps(
            {
                "timestamp": "2026-12-12T10:00:03Z",
                "level": "ERROR",
                "request_id": request_id,
                "msg": f"ERROR_RAW_MARKER {request_id}: original database failure text",
            }
        ),
        json.dumps(
            {
                "timestamp": "2026-12-12T10:00:04Z",
                "level": "INFO",
                "request_id": f"{request_id}0",
                "msg": f"NEAR_MATCH_MARKER {request_id}0",
            }
        ),
        json.dumps(
            {
                "level": "WARN",
                "request_id": request_id,
                "msg": f"UNDATED_EVENT_MARKER {request_id}",
            }
        ),
    ]
    worker_lines = [
        json.dumps(
            {
                "timestamp": "2026-12-12T10:00:02Z",
                "level": "WARN",
                "request_id": request_id,
                "msg": f"WORKER_EVENT_MARKER {request_id}",
            }
        )
    ]
    import_log(base_url, f"browser-smoke-api-{request_id}", api_lines)
    import_log(base_url, f"browser-smoke-worker-{request_id}", worker_lines)
    return request_id


def check_demo(page, screenshot_dir):
    from playwright.sync_api import expect

    gateway, orders, payments = DEMO_LOGS
    lines = {path: (ROOT / path).read_text(encoding="utf-8").splitlines() for path in DEMO_LOGS}
    ordered = [(gateway, 4), (orders, 3), (orders, 4), (payments, 1), (payments, 2), (gateway, 5)]
    request_id = "demo-order-205"
    query = page.locator("#request-trail-id")
    events = page.locator(".request-trail-event")

    def check_timeline():
        expect(query).to_have_value(request_id)
        expect(page.locator("#request-trail-status")).to_have_text(f"编号 {request_id}：找到 7 条日志事件")
        expected = [*ordered, (payments, 3)]
        expect(events.locator(".request-trail-location")).to_have_text(
            [f"{path} · 第 {number} 行" for path, number in expected]
        )
        expect(events.locator(".request-trail-raw")).to_have_text([lines[path][number - 1] for path, number in expected])
        expect(page.locator(".request-trail-event.undated .request-trail-raw")).to_have_text([lines[payments][2]])
        expect(events.locator(".request-trail-interval").last).to_have_text("不参与时间排序")

    results = page.locator("#results-list")
    results.get_by_role("button", name=f"request_id={request_id}", exact=True).first.click()
    check_timeline()
    page.locator("#request-trail-tools").screenshot(path=screenshot_dir / "request-timeline.png")

    query.fill(f"{request_id}0")
    page.get_by_role("button", name="查询轨迹").click()
    expect(events.locator(".request-trail-raw")).to_have_text([lines[payments][3]])
    query.fill(request_id)
    page.get_by_role("button", name="查询轨迹").click()
    check_timeline()

    failure = events.filter(has_text="模拟上游超时，授权失败")
    failure.get_by_role("button", name="查看原日志上下文").click()
    expect(page.locator("#request-trail-status")).to_have_text("已定位到原始日志行，并载入前后上下文。")
    card = results.locator(".log-card")
    expect(card.locator(".log-source")).to_have_text(str(payments))
    expect(card.locator(".log-line")).to_have_text("#2")
    expect(card.locator(".context-number")).to_have_text(["1", "2", "3", "4"])
    expect(card.locator(".context-raw")).to_have_text(lines[payments])
    expect(card.locator(".context-line.current .context-number")).to_have_text(["2"])
    card.screenshot(path=screenshot_dir / "request-timeline-context.png")
    print("内置演示验证通过：点击与手动查询均找到 7 条事件；相似编号仅命中 payments.jsonl 第 4 行；上下文定位到第 2 行。")


def check_preloaded_journey(page, screenshot_dir, logs):
    from playwright.sync_api import expect

    request_id = "journey-request-73"
    trace_id = "journey-trace-73"
    api_log, worker_log = [path.resolve() for path in logs]
    api_lines = api_log.read_text(encoding="utf-8").splitlines()
    worker_lines = worker_log.read_text(encoding="utf-8").splitlines()
    if len(api_lines) != 4 or len(worker_lines) != 3:
        raise AssertionError(
            f"请求演示日志应包含 4 行 API 记录和 3 行 worker 记录；"
            f"实际分别为 {len(api_lines)} 行和 {len(worker_lines)} 行"
        )

    query_input = page.locator("#query-input")
    query_input.fill("ERROR_RAW_MARKER")
    query_input.press("Enter")
    error_result = page.locator("#results-list .log-card")
    expect(error_result).to_have_count(1)
    expect(error_result.locator(".log-message")).to_contain_text("ERROR_RAW_MARKER")
    error_result.locator(
        f'.request-trail-link[data-request-trail-kind="request_id"][data-request-trail="{request_id}"]'
    ).click()

    query = page.locator("#request-trail-id")
    status = page.locator("#request-trail-status")
    events = page.locator(".request-trail-event")
    request_events = page.locator(".request-trail-event:not(.undated)")
    undated_events = page.locator(".request-trail-event.undated")
    expect(query).to_have_value(request_id)
    expect(status).to_have_text(f"编号 {request_id}：找到 4 条日志事件")
    expect(events).to_have_count(4)
    expect(request_events.locator(".request-trail-location")).to_have_text(
        [f"{api_log} · 第 1 行", f"{worker_log} · 第 1 行", f"{api_log} · 第 2 行"]
    )
    expect(request_events.locator(".request-trail-raw")).to_have_text(
        [api_lines[0], worker_lines[0], api_lines[1]]
    )
    expect(request_events.locator(".request-trail-interval")).to_have_text(
        ["首条可识别时间", "距上一事件 1.000 秒", "距上一事件 1.000 秒"]
    )
    expect(undated_events.locator(".request-trail-location")).to_have_text([f"{api_log} · 第 4 行"])
    expect(undated_events.locator(".request-trail-raw")).to_have_text([api_lines[3]])
    expect(undated_events.locator(".request-trail-interval")).to_have_text(["不参与时间排序"])
    request_raw = [line.inner_text() for line in events.locator(".request-trail-raw").all()]
    if any("NEAR_MATCH_MARKER" in raw or "TRACE_ONLY_MARKER" in raw for raw in request_raw):
        raise AssertionError(f"request_id 查询混入了相似编号或仅含 trace_id 的事件：{request_raw}")
    page.locator("#request-trail-tools").screenshot(path=screenshot_dir / "request-journey-timeline.png")

    error_result.locator(
        f'.request-trail-link[data-request-trail-kind="trace_id"][data-request-trail="{trace_id}"]'
    ).click()
    expect(query).to_have_value(trace_id)
    expect(status).to_have_text(f"编号 {trace_id}：找到 5 条日志事件")
    expect(events).to_have_count(5)
    trace_events = page.locator(".request-trail-event:not(.undated)")
    expect(trace_events.locator(".request-trail-location")).to_have_text(
        [
            f"{api_log} · 第 1 行",
            f"{worker_log} · 第 1 行",
            f"{api_log} · 第 2 行",
            f"{worker_log} · 第 2 行",
        ]
    )
    expect(trace_events.locator(".request-trail-raw")).to_have_text(
        [api_lines[0], worker_lines[0], api_lines[1], worker_lines[1]]
    )
    expect(trace_events.locator(".request-trail-interval")).to_have_text(
        ["首条可识别时间", "距上一事件 1.000 秒", "距上一事件 1.000 秒", "距上一事件 0.500 秒"]
    )
    trace_raw = [line.inner_text() for line in events.locator(".request-trail-raw").all()]
    if not any("TRACE_ONLY_MARKER" in raw for raw in trace_raw):
        raise AssertionError(f"trace_id 查询未包含仅含该字段的事件：{trace_raw}")
    if any("NEAR_MATCH_MARKER" in raw for raw in trace_raw):
        raise AssertionError(f"trace_id 查询混入了前缀相似但不相同的编号：{trace_raw}")

    error_event = events.filter(has_text="ERROR_RAW_MARKER")
    expect(error_event).to_have_count(1)
    error_raw = error_event.locator(".request-trail-raw").inner_text()
    if error_raw != api_lines[1] or "original database failure text" not in error_raw:
        raise AssertionError(f"时间线未保留原始错误日志行：{error_raw}")
    error_event.get_by_role("button", name="查看原日志上下文").click()
    expect(status).to_have_text("已定位到原始日志行，并载入前后上下文。")
    original_error = page.locator("#results-list .log-card")
    expect(original_error.locator(".log-source")).to_have_text(str(api_log))
    expect(original_error.locator(".log-line")).to_have_text("#2")
    context = original_error.locator(".context-content")
    expect(context.locator(".context-number")).to_have_text(["1", "2", "3", "4"])
    expect(context.locator(".context-raw")).to_have_text(api_lines)
    expect(context.locator(".context-line.current .context-raw")).to_have_text([api_lines[1]])
    page.screenshot(path=str(screenshot_dir / "request-journey-context.png"), full_page=True)
    print(
        "预载时间线验证通过：request_id 与 trace_id 精确隔离、跨文件事件按时间排序、"
        "无时间记录单独显示，且原始错误已定位到 api.jsonl 第 2 行。"
    )


def run_browser_checks(base_url, screenshot_dir, timeout, demo, journey_logs=None):
    try:
        from playwright.sync_api import sync_playwright
    except ImportError as error:
        raise RuntimeError("需要安装 Python playwright 包才能执行浏览器验证") from error

    screenshot_dir.mkdir(parents=True, exist_ok=True)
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
            if demo:
                check_demo(page, screenshot_dir)
            if journey_logs:
                check_preloaded_journey(page, screenshot_dir, journey_logs)
                if console_errors or page_errors or server_errors:
                    raise AssertionError(
                        "检测到浏览器错误："
                        f"控制台={console_errors}，页面异常={page_errors}，HTTP 5xx={server_errors}"
                    )
                return
            else:
                page.locator("#request-trail-tools > summary").click()
            request_id = seed_logs(base_url)
            page.locator("#request-trail-id").fill(request_id)
            page.get_by_role("button", name="查询轨迹").click()

            status = page.locator("#request-trail-status")
            status.wait_for(
                state="visible",
                timeout=timeout * 1000,
            )
            page.get_by_text(f"编号 {request_id}：找到 4 条日志事件", exact=True).wait_for(
                timeout=timeout * 1000
            )

            all_events = page.locator(".request-trail-event")
            timed_events = page.locator(".request-trail-event:not(.undated)")
            undated_events = page.locator(".request-trail-event.undated")
            if all_events.count() != 4 or timed_events.count() != 3 or undated_events.count() != 1:
                raise AssertionError(
                    f"时间线事件数量不符：总计={all_events.count()}，"
                    f"有时间={timed_events.count()}，无时间={undated_events.count()}"
                )

            timed_cards = timed_events.all()
            timed_raw = [card.locator(".request-trail-raw").inner_text() for card in timed_cards]
            expected_markers = ["FIRST_EVENT_MARKER", "WORKER_EVENT_MARKER", "ERROR_RAW_MARKER"]
            if [next((marker for marker in expected_markers if marker in raw), None) for raw in timed_raw] != expected_markers:
                raise AssertionError(f"时间线事件未按时间排序：{timed_raw}")
            if any("NEAR_MATCH_MARKER" in card.locator(".request-trail-raw").inner_text() for card in all_events.all()):
                raise AssertionError("时间线错误包含了前缀相似但不相同的 request_id")

            intervals = [card.locator(".request-trail-interval").inner_text() for card in timed_cards]
            if intervals[0] != "首条可识别时间" or intervals[1:] != ["距上一事件 1.000 秒"] * 2:
                raise AssertionError(f"事件时间间隔与预期不符：{intervals}")
            undated = undated_events.first
            if "UNDATED_EVENT_MARKER" not in undated.locator(".request-trail-raw").inner_text():
                raise AssertionError("缺少时间戳的事件未保留")
            if "不参与时间排序" not in undated.locator(".request-trail-interval").inner_text():
                raise AssertionError("缺少时间戳的事件未标注为不参与时间排序")

            error_card = next(
                card for card in timed_cards if "ERROR_RAW_MARKER" in card.locator(".request-trail-raw").inner_text()
            )
            error_raw = error_card.locator(".request-trail-raw").inner_text()
            if "original database failure text" not in error_raw:
                raise AssertionError(f"ERROR 事件未保留原始日志行：{error_raw}")
            if not demo:
                page.screenshot(path=str(screenshot_dir / "request-timeline.png"), full_page=True)

            error_card.get_by_role("button", name="查看原日志上下文").click()
            page.get_by_text("已定位到原始日志行，并载入前后上下文。", exact=True).wait_for(
                timeout=timeout * 1000
            )
            context = page.locator("#results-list .log-card .context-content").first
            context.get_by_text("ERROR_RAW_MARKER", exact=False).wait_for(timeout=timeout * 1000)
            context_text = context.inner_text()
            for marker in ["FIRST_EVENT_MARKER", "ERROR_RAW_MARKER", "NEAR_MATCH_MARKER"]:
                if marker not in context_text:
                    raise AssertionError(f"原始上下文缺少相邻日志标记 {marker}：{context_text}")
            if not demo:
                page.screenshot(path=str(screenshot_dir / "request-timeline-context.png"), full_page=True)

            missing_id = f"browser-smoke-missing-{uuid.uuid4().hex[:12]}"
            page.locator("#request-trail-id").fill(missing_id)
            page.get_by_role("button", name="查询轨迹").click()
            page.get_by_text(f"编号 {missing_id}：没有找到匹配日志", exact=True).wait_for(
                timeout=timeout * 1000
            )
            if page.locator(".request-trail-event").count() != 0:
                raise AssertionError("清空查询后仍显示旧的时间线事件")
            if not page.locator("#request-trail-export").is_hidden():
                raise AssertionError("清空查询后仍显示旧的导出按钮")

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    "检测到浏览器错误："
                    f"控制台={console_errors}，页面异常={page_errors}，HTTP 5xx={server_errors}"
                )
        except Exception:
            if page is not None:
                try:
                    page.screenshot(path=str(screenshot_dir / "request-timeline-failure.png"), full_page=True)
                except Exception:
                    pass
            raise
        finally:
            browser.close()


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def main():
    args = parse_args()
    process = None
    try:
        if args.preloaded_journey and (args.base_url or len(args.log) != 2):
            raise ValueError("--preloaded-journey 需要恰好两个 --log 文件，并由此脚本启动服务器")
        if args.base_url:
            base_url = server_root(args.base_url)
        else:
            process, base_url = start_server(args.binary, args.log, args.timeout)
        run_browser_checks(
            base_url,
            args.screenshot_dir,
            args.timeout,
            demo=not args.log and not args.base_url,
            journey_logs=args.log if args.preloaded_journey else None,
        )
    except Exception as error:
        print(f"浏览器冒烟验证失败：{error}", file=sys.stderr)
        return 1
    finally:
        stop_server(process)
    print("浏览器冒烟验证通过：时间排序、间隔、编号精确匹配、无时间事件、原始上下文及重新查询均正常。")
    print(f"截图目录：{args.screenshot_dir.resolve()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
