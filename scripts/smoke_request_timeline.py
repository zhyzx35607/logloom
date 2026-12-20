#!/usr/bin/env python3
"""构建真实二进制，并用临时多文件日志验证请求时间线 CLI 与网页。"""

import argparse
import json
import os
import queue
import re
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REQUEST_ID = "smoke-req-17"
FORMAL_REQUEST_ID = "req-42"


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--screenshots-dir",
        type=Path,
        default=Path(tempfile.gettempdir()) / "logloom-request-timeline-screenshots",
        help="浏览器截图目录（默认位于系统临时目录）",
    )
    parser.add_argument("--timeout", type=float, default=20, help="浏览器等待秒数")
    return parser.parse_args()


def target_directory():
    configured = os.environ.get("CARGO_TARGET_DIR", "target")
    path = Path(configured)
    return path if path.is_absolute() else ROOT / path


def make_logs(directory):
    logs = {
        "api.jsonl": [
            {"timestamp": "2026-12-15T10:00:03Z", "level": "INFO", "request_id": REQUEST_ID, "service": "gateway", "message": "API_EVENT_MARKER received"},
            {"timestamp": "2026-12-15T10:00:04Z", "level": "INFO", "request_id": f"{REQUEST_ID}0", "service": "gateway", "message": "NEAR_MATCH_MARKER must stay separate"},
            {"timestamp": "2026-12-15T10:00:02Z", "level": "INFO", "request_id": REQUEST_ID, "service": "gateway", "message": "TIED_API_MARKER stable first"},
            {"level": "WARN", "request_id": REQUEST_ID, "service": "gateway", "message": "UNDATED_MARKER no timestamp"},
            {"timestamp": "2026-12-15T10:00:07Z", "level": "INFO", "context": {"requestId": "custom-42"}, "service": "gateway", "message": "CUSTOM_API_MARKER exact custom field"},
            {"timestamp": "2026-12-15T10:00:08Z", "level": "INFO", "context": {"requestId": "custom-420"}, "service": "gateway", "message": "CUSTOM_NEAR_MATCH_MARKER must stay separate"},
        ],
        "worker.jsonl": [
            {"timestamp": "2026-12-15T10:00:01Z", "level": "INFO", "request_id": REQUEST_ID, "service": "orders", "message": "WORKER_EVENT_MARKER accepted"},
            {"timestamp": "2026-12-15T10:00:02Z", "level": "WARN", "request_id": REQUEST_ID, "service": "orders", "message": "TIED_WORKER_MARKER stable second"},
            {"timestamp": "2026-12-15T10:00:06Z", "level": "INFO", "context": {"requestId": "custom-42"}, "service": "orders", "message": "CUSTOM_WORKER_MARKER exact custom field"},
        ],
        "trace.jsonl": [
            {"timestamp": "2026-12-15T10:00:05Z", "level": "INFO", "trace_id": REQUEST_ID, "service": "payments", "message": "TRACE_ONLY_MARKER different field"},
        ],
    }
    paths = []
    raw_lines = {}
    for filename, entries in logs.items():
        path = directory / filename
        lines = [json.dumps(entry, ensure_ascii=False) for entry in entries]
        path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        paths.append(path)
        raw_lines[path] = lines
    return paths, raw_lines


def run_cli(binary, paths, raw_lines):
    result = subprocess.run(
        [str(binary), "request-timeline", REQUEST_ID, *map(str, paths), "--kind", "request_id", "--json"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    timeline = json.loads(result.stdout)
    expected = [
        (paths[1], 1, "WORKER_EVENT_MARKER"),
        (paths[0], 3, "TIED_API_MARKER"),
        (paths[1], 2, "TIED_WORKER_MARKER"),
        (paths[0], 1, "API_EVENT_MARKER"),
    ]
    expected_metadata = [("orders", "INFO"), ("gateway", "INFO"), ("orders", "WARN"), ("gateway", "INFO")]
    events = timeline["events"]
    observed = [(Path(event["source"]), event["line_number"]) for event in events]
    assert observed == [(path, line) for path, line, _ in expected], f"CLI 来源、行号或稳定排序错误：{observed}"
    assert all(marker in event["raw"] for event, (_, _, marker) in zip(events, expected)), "CLI 原始日志内容错误"
    assert [(event["service"], event["level"]) for event in events] == expected_metadata, "CLI JSON 服务或级别错误"
    assert [event["raw"] for event in timeline["undated_events"]] == [raw_lines[paths[0]][3]], "CLI 无时间记录错误"
    assert (timeline["undated_events"][0]["service"], timeline["undated_events"][0]["level"]) == ("gateway", "WARN"), "CLI JSON 无时间事件服务或级别错误"
    assert all(REQUEST_ID + "0" not in event["raw"] for event in events + timeline["undated_events"]), "CLI 混入相似编号"

    human = subprocess.run(
        [str(binary), "request-timeline", REQUEST_ID, *map(str, paths), "--kind", "request_id"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.splitlines()
    human_positions = []
    for (path, line, marker), (service, level) in zip(expected, expected_metadata):
        raw = raw_lines[path][line - 1]
        raw_position = human.index(f"  {raw}")
        metadata = human[raw_position - 1]
        assert f"{path}:{line} 服务={service} [{level}]" in metadata, f"CLI 文本事件服务或级别错误：{metadata}"
        assert marker in human[raw_position], f"CLI 文本事件原始日志错误：{human[raw_position]}"
        human_positions.append(raw_position)
    assert human_positions == sorted(human_positions), "CLI 文本事件未按时间稳定排序"
    undated_raw = f"  {raw_lines[paths[0]][3]}"
    undated_position = human.index(undated_raw)
    assert f"{paths[0]}:4 服务=gateway [WARN]" in human[undated_position - 1], "CLI 文本无时间事件服务或级别错误"
    assert "NEAR_MATCH_MARKER" not in "\n".join(human), "CLI 文本混入相似编号"

    trace = subprocess.run(
        [str(binary), "request-timeline", REQUEST_ID, *map(str, paths), "--kind", "trace_id", "--json"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    trace_timeline = json.loads(trace.stdout)
    assert len(trace_timeline["events"]) == 1, "CLI 未按所选 trace_id 字段筛选"
    assert trace_timeline["events"][0]["raw"] == raw_lines[paths[2]][0]
    assert (trace_timeline["events"][0]["service"], trace_timeline["events"][0]["level"]) == ("payments", "INFO"), "CLI trace_id 服务或级别错误"
    print("CLI 通过：字段精确匹配、相似编号隔离、稳定时间顺序、服务/级别、来源行号和原始日志。")


def make_formal_logs(directory):
    directory.mkdir(parents=True)
    logs = {
        "api.jsonl": [
            {"timestamp": "2026-12-15T10:00:04Z", "request_id": FORMAL_REQUEST_ID, "service": "gateway", "message": "FORMAL_API_LATE_MARKER"},
            {"timestamp": "2026-12-15T10:00:02Z", "request_id": FORMAL_REQUEST_ID, "service": "gateway", "message": "FORMAL_DUPLICATE_MARKER"},
            {"timestamp": "2026-12-15T10:00:05Z", "request_id": f"{FORMAL_REQUEST_ID}0", "service": "gateway", "message": "FORMAL_NEAR_MATCH_MARKER"},
        ],
        "worker.jsonl": [
            {"timestamp": "2026-12-15T10:00:01Z", "request_id": FORMAL_REQUEST_ID, "service": "orders", "message": "FORMAL_WORKER_EARLY_MARKER"},
            {"timestamp": "2026-12-15T10:00:02Z", "request_id": FORMAL_REQUEST_ID, "service": "gateway", "message": "FORMAL_DUPLICATE_MARKER"},
            {"timestamp": "2026-12-15T10:00:03Z", "request_id": FORMAL_REQUEST_ID, "service": "orders", "message": "FORMAL_WORKER_MIDDLE_MARKER"},
        ],
    }
    paths = []
    raw_lines = {}
    for filename, entries in logs.items():
        path = directory / filename
        lines = [json.dumps(entry, ensure_ascii=False) for entry in entries]
        path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        paths.append(path)
        raw_lines[path] = lines
    return paths, raw_lines


def run_formal_timeline(binary, input_directory, paths, raw_lines, output_directory):
    output_directory.mkdir(parents=True)
    snapshots = {path: path.read_bytes() for path in paths}
    report_path = output_directory / "req-42.md"
    subprocess.run(
        [
            str(binary),
            "timeline",
            "--request-id",
            FORMAL_REQUEST_ID,
            "--input",
            str(input_directory),
            "--output",
            str(report_path),
        ],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    markdown = report_path.read_text(encoding="utf-8")

    markers = [
        "FORMAL_WORKER_EARLY_MARKER",
        "FORMAL_DUPLICATE_MARKER",
        "FORMAL_WORKER_MIDDLE_MARKER",
        "FORMAL_API_LATE_MARKER",
    ]
    positions = [markdown.index(marker) for marker in markers]
    if positions != sorted(positions):
        raise AssertionError("正式 timeline Markdown 未按跨文件事件时间排序")
    if markdown.count("FORMAL_DUPLICATE_MARKER") != 2:
        raise AssertionError("正式 timeline Markdown 未保留两个重复事件")
    if "FORMAL_NEAR_MATCH_MARKER" in markdown:
        raise AssertionError("正式 timeline Markdown 混入相似请求编号")

    expected_events = [
        (paths[1], 1, raw_lines[paths[1]][0], "2026-12-15T10:00:01Z"),
        (paths[0], 2, raw_lines[paths[0]][1], "2026-12-15T10:00:02Z"),
        (paths[1], 2, raw_lines[paths[1]][1], "2026-12-15T10:00:02Z"),
        (paths[1], 3, raw_lines[paths[1]][2], "2026-12-15T10:00:03Z"),
        (paths[0], 1, raw_lines[paths[0]][0], "2026-12-15T10:00:04Z"),
    ]
    for path, line_number, raw, timestamp in expected_events:
        source_and_line = f"- Source path: {path}\n- Line number: {line_number}\n"
        if source_and_line not in markdown:
            raise AssertionError(f"正式 timeline Markdown 缺少来源行号：{path.name}:{line_number}")
        if raw not in markdown:
            raise AssertionError(f"正式 timeline Markdown 缺少原始日志：{raw}")
        if timestamp not in markdown:
            raise AssertionError(f"正式 timeline Markdown 缺少时间戳：{timestamp}")

    if any(path.read_bytes() != snapshot for path, snapshot in snapshots.items()):
        raise AssertionError("正式 timeline 命令修改了输入日志")

    no_match_path = output_directory / "no-match.md"
    subprocess.run(
        [
            str(binary),
            "timeline",
            "--request-id",
            "absent-req-42",
            "--input",
            str(input_directory),
            "--output",
            str(no_match_path),
        ],
        cwd=ROOT,
        check=True,
        capture_output=True,
        text=True,
    )
    no_match_markdown = no_match_path.read_text(encoding="utf-8")
    if "absent-req-42" not in no_match_markdown:
        raise AssertionError("正式 timeline 无匹配 Markdown 未标明查询编号")
    if any(marker in no_match_markdown for marker in markers) or "FORMAL_NEAR_MATCH_MARKER" in no_match_markdown:
        raise AssertionError("正式 timeline 无匹配 Markdown 包含日志事件")
    if any(path.read_bytes() != snapshot for path, snapshot in snapshots.items()):
        raise AssertionError("正式 timeline 无匹配查询修改了输入日志")
    print("正式 timeline CLI 通过：跨文件时间排序、重复保留、无匹配、Markdown 来源/行号/原文/时间及输入只读。")


def start_server(binary, paths, timeout):
    process = subprocess.Popen(
        [str(binary), *map(str, paths), "--no-open"],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
    )
    output = queue.Queue()

    def collect():
        for line in process.stdout:
            output.put(line.rstrip())

    threading.Thread(target=collect, daemon=True).start()
    startup = []
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            line = output.get(timeout=0.1)
            startup.append(line)
            match = re.search(r"https?://127\.0\.0\.1:\d+", line)
            if match:
                return process, match.group(0)
        except queue.Empty:
            if process.poll() is not None:
                break
    stop_server(process)
    raise RuntimeError("本地工作台未能启动：\n" + "\n".join(startup))


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def escape_markdown(value):
    return re.sub(r"([\\`*_{}\[\]()#+\-.!|>])", r"\\\1", str(value))


def check_browser(base_url, paths, raw_lines, screenshots_dir, timeout):
    try:
        from playwright.sync_api import sync_playwright
    except ImportError as error:
        raise RuntimeError("缺少 Playwright Python 包；请在临时虚拟环境安装 playwright") from error

    screenshots_dir.mkdir(parents=True, exist_ok=True)
    console_errors = []
    page_errors = []
    server_errors = []
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            page = browser.new_page(viewport={"width": 1440, "height": 1100})
            page.set_default_timeout(timeout * 1000)
            page.on("console", lambda message: console_errors.append(message.text) if message.type == "error" else None)
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on("response", lambda response: server_errors.append(f"{response.status} {response.url}") if response.status >= 500 else None)
            page.route("**/favicon.ico", lambda route: route.fulfill(status=204, body=""))
            page.goto(base_url, wait_until="networkidle", timeout=timeout * 1000)
            page.locator("#request-trail-tools > summary").click()
            page.locator("#request-trail-id").fill(REQUEST_ID)
            page.locator("#request-trail-kind").select_option("request_id")
            page.get_by_role("button", name="查询轨迹").click()
            page.get_by_text(f"编号 {REQUEST_ID}：找到 5 条日志事件", exact=True).wait_for()

            events = page.locator(".request-trail-event")
            dated = page.locator(".request-trail-event:not(.undated)")
            undated = page.locator(".request-trail-event.undated")
            expected = [(paths[1], 1), (paths[0], 3), (paths[1], 2), (paths[0], 1)]
            expected_metadata = [("orders", "INFO"), ("gateway", "INFO"), ("orders", "WARN"), ("gateway", "INFO")]
            locations = [f"{path} · 第 {line} 行" for path, line in expected] + [f"{paths[0]} · 第 4 行"]
            if events.locator(".request-trail-location").all_text_contents() != locations:
                raise AssertionError("网页来源、原始行号或稳定顺序错误")
            if [card.locator(".request-trail-raw").text_content() for card in dated.all()] != [
                raw_lines[path][line - 1] for path, line in expected
            ]:
                raise AssertionError("网页时间线原始行不匹配")
            for card, (service, level) in zip(dated.all(), expected_metadata):
                if card.locator(".request-trail-service").inner_text() != f"服务：{service}":
                    raise AssertionError("网页事件卡片服务错误")
                if card.locator(".level-badge").inner_text() != level:
                    raise AssertionError("网页事件卡片级别错误")
            if undated.count() != 1 or undated.locator(".request-trail-raw").text_content() != raw_lines[paths[0]][3]:
                raise AssertionError("网页无时间事件未单独保留")
            if undated.locator(".request-trail-service").inner_text() != "服务：gateway" or undated.locator(".level-badge").inner_text() != "WARN":
                raise AssertionError("网页无时间事件卡片服务或级别错误")
            if any("NEAR_MATCH_MARKER" in card.locator(".request-trail-raw").text_content() for card in events.all()):
                raise AssertionError("网页时间线混入相似编号")
            if "不参与时间排序" not in undated.locator(".request-trail-interval").inner_text():
                raise AssertionError("网页未标明无时间事件不参与排序")
            page.screenshot(path=str(screenshots_dir / "request-timeline.png"), full_page=True)

            with page.expect_download() as download_info:
                page.locator("#request-trail-export").click()
            download = download_info.value
            expected_filename = f"请求轨迹-{REQUEST_ID}.md"
            if download.suggested_filename != expected_filename:
                raise AssertionError(f"网页导出文件名错误：{download.suggested_filename}")
            export_path = screenshots_dir / expected_filename
            download.save_as(str(export_path))
            exported = export_path.read_text(encoding="utf-8")
            exported_raw = [raw_lines[path][line - 1] for path, line in expected]
            raw_positions = [exported.index(f"```\n{raw}\n```") for raw in exported_raw]
            if raw_positions != sorted(raw_positions):
                raise AssertionError("导出文本未按时间顺序排列原始日志")
            export_metadata = [
                (paths[1], 1, "INFO", "orders"),
                (paths[0], 3, "INFO", "gateway"),
                (paths[1], 2, "WARN", "orders"),
                (paths[0], 1, "INFO", "gateway"),
            ]
            title = f"# {escape_markdown(f'请求轨迹：{REQUEST_ID}')}\n"
            if not exported.startswith(title):
                raise AssertionError("导出文本缺少当前请求编号")
            if any(
                f"- 级别：{escape_markdown(level)}\n"
                f"- 服务：{escape_markdown(service)}\n"
                f"- 来源：{escape_markdown(source)} · 第 {escape_markdown(line)} 行"
                not in exported
                for source, line, level, service in export_metadata
            ):
                raise AssertionError("导出文本缺少事件来源、行号、级别或服务")
            undated_metadata = (
                f"- 级别：WARN\n"
                f"- 服务：gateway\n"
                f"- 来源：{escape_markdown(paths[0])} · 第 4 行"
            )
            if (
                "## 缺少可识别时间的事件（未参与排序）" not in exported
                or f"{undated_metadata}\n\n```\n{raw_lines[paths[0]][3]}\n```" not in exported
            ):
                raise AssertionError("导出文本未保留无时间事件")
            if "NEAR_MATCH_MARKER" in exported:
                raise AssertionError("导出文本混入相似请求编号")

            raw_details = events.first.locator("details.request-trail-raw-details")
            raw_text = raw_details.locator(".request-trail-raw")
            if raw_details.evaluate("element => element.open") or raw_text.is_visible():
                raise AssertionError("网页原始日志详情初始状态应为收起")
            raw_details.locator("summary").click()
            if not raw_details.evaluate("element => element.open") or not raw_text.is_visible():
                raise AssertionError("点击后网页原始日志详情未展开")
            if raw_text.inner_text() != raw_lines[paths[1]][0]:
                raise AssertionError("点击展开后的网页原始日志内容错误")
            page.screenshot(path=str(screenshots_dir / "request-timeline-expanded-raw.png"), full_page=True)

            page.locator("#request-trail-kind").select_option("trace_id")
            page.get_by_role("button", name="查询轨迹").click()
            page.get_by_text(f"编号 {REQUEST_ID}：找到 1 条日志事件", exact=True).wait_for()
            if events.locator(".request-trail-raw").all_text_contents() != [raw_lines[paths[2]][0]]:
                raise AssertionError("网页未按所选 trace_id 字段精确查询")

            page.locator("#request-trail-kind").select_option("request_id")
            page.get_by_role("button", name="查询轨迹").click()
            page.get_by_text(f"编号 {REQUEST_ID}：找到 5 条日志事件", exact=True).wait_for()
            api_event = events.filter(has_text="API_EVENT_MARKER")
            api_event.get_by_role("button", name="查看原日志上下文").click()
            page.get_by_text("已定位到原始日志行，并载入前后上下文。", exact=True).wait_for()
            context = page.locator("#results-list .log-card .context-content").first
            context.get_by_text("API_EVENT_MARKER", exact=False).wait_for()
            context_raw = context.locator(".result-context-raw").all_text_contents()
            if context_raw != raw_lines[paths[0]]:
                raise AssertionError(f"网页展开的来源上下文原文错误：实际={context_raw!r}，期望={raw_lines[paths[0]]!r}")
            if page.locator("#results-list .log-card .log-line").inner_text() != "#1":
                raise AssertionError("网页原文展开定位的文件行号错误")
            page.screenshot(path=str(screenshots_dir / "request-timeline-context.png"), full_page=True)

            page.locator("#request-trail-field").fill("context.requestId")
            page.locator("#request-trail-id").fill("custom-42")
            page.get_by_role("button", name="查询轨迹").click()
            page.get_by_text("字段 context.requestId=custom-42：找到 2 条日志事件", exact=True).wait_for()
            custom_locations = [f"{paths[1]} · 第 3 行", f"{paths[0]} · 第 5 行"]
            if events.locator(".request-trail-location").all_text_contents() != custom_locations:
                raise AssertionError("网页自定义字段未跨文件精确匹配来源和行号")
            if events.locator(".request-trail-raw").all_text_contents() != [
                raw_lines[paths[1]][2],
                raw_lines[paths[0]][4],
            ]:
                raise AssertionError("网页自定义字段查询混入相似字段值或原始日志错误")

            page.locator("#request-trail-id").fill("custom-missing-42")
            page.get_by_role("button", name="查询轨迹").click()
            page.get_by_text("字段 context.requestId=custom-missing-42：没有找到匹配日志", exact=True).wait_for()
            if page.locator(".request-trail-events .empty-state strong").inner_text() != "没有找到相关日志":
                raise AssertionError("网页无结果状态缺少中文提示")
            if "请检查编号、字段名、字段值或文本提取正则" not in page.locator(".request-trail-events .empty-state").inner_text():
                raise AssertionError("网页无结果状态缺少查询建议")
            if page.locator("#request-trail-export").is_visible():
                raise AssertionError("网页无结果时不应显示 Markdown 下载")

            if console_errors or page_errors or server_errors:
                raise AssertionError(f"浏览器错误：console={console_errors}, page={page_errors}, HTTP 5xx={server_errors}")
        except Exception:
            try:
                page.screenshot(path=str(screenshots_dir / "request-timeline-failure.png"), full_page=True)
            except Exception:
                pass
            raise
        finally:
            browser.close()
    print("浏览器通过：时间顺序、来源行号、字段选择、自定义字段精确匹配、中文无结果提示、原文展开及 Markdown 下载。")
    print(f"导出通过：{expected_filename}，包含排序后的级别/来源/行号/原文和无时间事件。")


def main():
    args = arguments()
    process = None
    with tempfile.TemporaryDirectory(prefix="logloom-request-timeline-") as temporary:
        paths, raw_lines = make_logs(Path(temporary))
        formal_input_directory = Path(temporary) / "formal-input"
        formal_paths, formal_raw_lines = make_formal_logs(formal_input_directory)
        try:
            subprocess.run(["cargo", "build", "--locked", "--bin", "logloom"], cwd=ROOT, check=True)
            binary = target_directory() / "debug" / "logloom"
            if not binary.is_file():
                raise FileNotFoundError(f"构建后未找到二进制：{binary}")
            run_formal_timeline(
                binary,
                formal_input_directory,
                formal_paths,
                formal_raw_lines,
                Path(temporary) / "formal-reports",
            )
            run_cli(binary, paths, raw_lines)
            process, base_url = start_server(binary, paths, args.timeout)
            check_browser(base_url, paths, raw_lines, args.screenshots_dir, args.timeout)
        except Exception as error:
            print(f"请求时间线 smoke 失败：{error}", file=sys.stderr)
            return 1
        finally:
            stop_server(process)
    print(f"截图已保存：{args.screenshots_dir.resolve()}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
