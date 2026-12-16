#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (($# > 1)); then
    printf '用法：%s [logloom 二进制文件]\n' "${BASH_SOURCE[0]}" >&2
    exit 2
fi

if (($# == 1)); then
    logloom_bin=$1
elif [[ -n ${LOGLOOM_BIN:-} ]]; then
    logloom_bin=$LOGLOOM_BIN
else
    target_dir=${CARGO_TARGET_DIR:-target}
    if [[ $target_dir != /* ]]; then
        target_dir="$repo_root/$target_dir"
    fi
    if [[ -x "$target_dir/debug/logloom" ]]; then
        logloom_bin="$target_dir/debug/logloom"
    elif [[ -x "$target_dir/release/logloom" ]]; then
        logloom_bin="$target_dir/release/logloom"
    else
        printf '未找到 Logloom 可执行文件。请传入二进制路径、设置 LOGLOOM_BIN，或先构建 target/debug/logloom / target/release/logloom。\n' >&2
        exit 1
    fi
fi

if [[ $logloom_bin != /* ]]; then
    logloom_bin="$PWD/$logloom_bin"
fi
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom 二进制文件不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf '事件时间线冒烟验证需要 python3。\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-event-timeline.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

python3 - "$logloom_bin" "$tmp_dir" <<'PY'
import hashlib
import json
import os
import re
import shlex
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import Request, urlopen


binary = Path(sys.argv[1]).resolve()
directory = Path(sys.argv[2]).resolve()
api_log = directory / "api service.jsonl"
worker_log = directory / "worker.log"
bookmark_file = directory / "bookmarks.json"
server_log = directory / "server.log"
marker = "EVENT_TIMELINE_SMOKE_MARKER"


def log_line(timestamp, level="ERROR", message=None):
    return json.dumps(
        {
            "timestamp": timestamp,
            "level": level,
            "message": message or f"{marker} request timeout",
        },
        ensure_ascii=False,
        separators=(",", ":"),
    )


api_lines = [
    log_line("2026-12-16T10:01:30Z"),
    log_line("2026-12-16T10:00:00Z"),
    log_line("2026-12-16T10:00:10Z"),
    log_line("2026-12-16T10:01:10Z", "WARN"),
    log_line("2026-12-16T10:02:10Z"),
    log_line("2026-12-16T10:01:00Z"),
    log_line("2026-12-16T09:59:59Z"),
    log_line("2026-12-16T10:01:10Z", message="non-matching request failure"),
]
worker_lines = [
    log_line("2026-12-16T10:00:00Z"),
    log_line("2026-12-16T10:00:40Z"),
    log_line("2026-12-16T10:01:30Z"),
    log_line("2026-12-16T10:01:59Z"),
    log_line("2026-12-16T10:02:10Z"),
]
api_log.write_text("\n".join(api_lines) + "\n", encoding="utf-8")
worker_log.write_text("\n".join(worker_lines) + "\n", encoding="utf-8")
source_digests = {
    path: hashlib.sha256(path.read_bytes()).hexdigest()
    for path in (api_log, worker_log)
}

bookmark_file.write_text(
    json.dumps(
        {
            "version": 1,
            "bookmarks": [
                {
                    "id": "",
                    "source": str(api_log),
                    "line_number": 3,
                    "timestamp": "2026-12-16T10:00:10Z",
                    "level": "ERROR",
                    "message": f"{marker} request timeout",
                    "raw": api_lines[2],
                    "note": "event timeline smoke bookmark",
                    "context": [],
                    "updated_at": 1,
                }
            ],
        },
        ensure_ascii=False,
    ),
    encoding="utf-8",
)

environment = os.environ.copy()
environment["LOGLOOM_BOOKMARKS"] = str(bookmark_file)
environment["LOGLOOM_SAVED_SEARCHES"] = str(directory / "saved-searches.json")
window_seconds = 60
time_from = "2026-12-16T10:00:00Z"
time_to = "2026-12-16T10:01:59Z"
filters = [
    "--window",
    "60s",
    "--level",
    "ERROR",
    "--query",
    marker,
    "--from",
    time_from,
    "--to",
    time_to,
]


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def timestamp_seconds(value):
    return int(datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp())


def run_cli(arguments):
    command = [str(binary), *map(str, arguments)]
    print(f"+ {shlex.join(command)}", flush=True)
    completed = subprocess.run(
        command,
        cwd=directory,
        env=environment,
        capture_output=True,
        text=True,
    )
    if completed.returncode != 0:
        raise AssertionError(
            f"Logloom CLI 退出码为 {completed.returncode}:\n"
            f"stdout:\n{completed.stdout}\nstderr:\n{completed.stderr}"
        )
    return completed.stdout


def validate_timeline(timeline, label):
    require(timeline.get("window_seconds") == window_seconds, f"{label}: 时间窗口错误：{timeline!r}")
    require(timeline.get("matched_count") == 8, f"{label}: 匹配总数应为 8：{timeline!r}")
    events = timeline.get("events")
    require(isinstance(events, list) and len(events) == 2, f"{label}: 应按分钟聚合为两个事件：{timeline!r}")
    expected_starts = [
        timestamp_seconds("2026-12-16T10:00:00Z"),
        timestamp_seconds("2026-12-16T10:01:00Z"),
    ]
    require(
        [event.get("bucket_start") for event in events] == expected_starts,
        f"{label}: 事件窗口未按 epoch 时间升序排列：{events!r}",
    )
    require(
        [event.get("hit_count") for event in events] == [4, 4],
        f"{label}: 窗口命中数量不正确：{events!r}",
    )
    require(
        [event.get("first_time") for event in events]
        == ["2026-12-16T10:00:00Z", "2026-12-16T10:01:00Z"],
        f"{label}: 窗口内首条时间不正确：{events!r}",
    )
    require(
        [event.get("last_time") for event in events]
        == ["2026-12-16T10:00:40Z", "2026-12-16T10:01:59Z"],
        f"{label}: 窗口内末条时间不正确：{events!r}",
    )
    for event in events:
        require(
            event.get("source_counts") == {str(api_log): 2, str(worker_log): 2},
            f"{label}: 各来源命中计数不正确：{event!r}",
        )

    first_hit = events[0].get("representative_hit", {})
    require(
        first_hit.get("source") == str(api_log)
        and first_hit.get("line_number") == 2
        and first_hit.get("raw") == api_lines[1]
        and first_hit.get("timestamp") == "2026-12-16T10:00:00Z"
        and first_hit.get("level") == "ERROR"
        and first_hit.get("bookmarked") is False,
        f"{label}: 最早代表日志、原文或收藏状态不正确：{first_hit!r}",
    )
    first_bookmarked_hits = events[0].get("bookmarked_hits")
    require(
        isinstance(first_bookmarked_hits, list)
        and len(first_bookmarked_hits) == 1
        and first_bookmarked_hits[0].get("source") == str(api_log)
        and first_bookmarked_hits[0].get("line_number") == 3
        and first_bookmarked_hits[0].get("raw") == api_lines[2]
        and first_bookmarked_hits[0].get("bookmarked") is True,
        f"{label}: 非代表日志收藏信息不正确：{first_bookmarked_hits!r}",
    )
    second_hit = events[1].get("representative_hit", {})
    require(
        second_hit.get("source") == str(api_log)
        and second_hit.get("line_number") == 6
        and second_hit.get("bookmarked") is False,
        f"{label}: 第二个窗口的代表日志不正确：{second_hit!r}",
    )
    require(
        events[1].get("bookmarked_hits") == [],
        f"{label}: 第二个窗口不应包含收藏日志：{events[1]!r}",
    )


def read_http(base_url, path):
    request = Request(f"{base_url}{path}", headers={"Accept": "application/json, text/html, */*"})
    try:
        with urlopen(request, timeout=5) as response:
            body = response.read().decode("utf-8")
            require(response.status < 500, f"HTTP {path} 返回服务器错误 {response.status}")
            require(response.status == 200, f"HTTP {path} 返回非预期状态码 {response.status}")
            return body, response.headers.get("Content-Type", "")
    except HTTPError as error:
        raise AssertionError(f"HTTP {path} 返回状态码 {error.code}：{error.read().decode('utf-8', errors='replace')}") from error
    except URLError as error:
        raise AssertionError(f"HTTP {path} 请求失败：{error}") from error


def stop_server(process, output):
    if process is not None and process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)
    if output is not None:
        output.close()


def verify_source_digests(label):
    for path, expected_digest in source_digests.items():
        actual_digest = hashlib.sha256(path.read_bytes()).hexdigest()
        require(actual_digest == expected_digest, f"{label}: 原始日志意外被修改：{path}")


server_process = None
server_output = None
try:
    json_output = run_cli(
        [
            "event-timeline",
            api_log,
            worker_log,
            *filters,
            "--format",
            "json",
        ]
    )
    cli_timeline = json.loads(json_output)
    validate_timeline(cli_timeline, "CLI JSON")
    print("CLI JSON passed: filtered hit counts, ordered buckets, source counts, representative raw row, and bookmark.")

    markdown = run_cli(
        [
            "event-timeline",
            api_log,
            worker_log,
            *filters,
            "--format",
            "markdown",
        ]
    )
    require("# 事件时间线" in markdown, "CLI Markdown: 缺少时间线标题")
    require("匹配数量：8" in markdown, "CLI Markdown: 匹配总数错误")
    require(f"{api_log}:3 ★" in markdown, "CLI Markdown: 未显示非代表收藏日志来源、行号或收藏标记")
    require(api_lines[2] in markdown, "CLI Markdown: 未保留收藏日志原文")
    print("CLI Markdown passed: report summary, source location, bookmark marker, and raw log.")

    export_path = directory / "timeline-export.json"
    export_message = run_cli(
        [
            "event-timeline",
            api_log,
            worker_log,
            *filters,
            "--format",
            "json",
            "--output",
            export_path,
        ]
    )
    require(str(export_path) in export_message, "CLI JSON export: 输出确认信息缺少目标路径")
    exported_timeline = json.loads(export_path.read_text(encoding="utf-8"))
    validate_timeline(exported_timeline, "CLI JSON export")
    print("CLI export passed: JSON output file contains the expected filtered timeline.")

    warn_output = run_cli(
        ["event-timeline", api_log, worker_log, "--window", "60s", "--level", "WARN", "--query", marker, "--json"]
    )
    warn_timeline = json.loads(warn_output)
    require(
        warn_timeline.get("matched_count") == 1
        and len(warn_timeline.get("events", [])) == 1
        and warn_timeline["events"][0]["representative_hit"]["line_number"] == 4,
        f"CLI 独立级别筛选不正确：{warn_timeline!r}",
    )
    print("CLI filter passed: WARN-only selection returns the expected source line.")

    server_command = [str(binary), str(api_log), str(worker_log), "--follow", "--no-open"]
    print(f"+ {shlex.join(server_command)}", flush=True)
    server_output = server_log.open("w", encoding="utf-8")
    server_process = subprocess.Popen(
        server_command,
        cwd=directory,
        env=environment,
        stdout=server_output,
        stderr=subprocess.STDOUT,
        text=True,
    )

    base_url = None
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        if server_process.poll() is not None:
            raise AssertionError(
                f"Logloom HTTP server 提前退出（{server_process.returncode}）：\n"
                f"{server_log.read_text(encoding='utf-8', errors='replace')}"
            )
        startup = server_log.read_text(encoding="utf-8", errors="replace")
        match = re.search(r"http://127\.0\.0\.1:\d+/?", startup)
        if match:
            base_url = match.group(0).rstrip("/")
            break
        time.sleep(0.1)
    require(base_url is not None, "等待 Logloom HTTP 服务超时；请检查临时服务日志")

    read_http(base_url, "/")
    read_http(base_url, "/app.js")
    api_parameters = urlencode(
        {
            "window_seconds": str(window_seconds),
            "q": marker,
            "level": "ERROR",
            "from": time_from,
            "to": time_to,
        }
    )
    json_path = f"/api/event-timeline?{api_parameters}&format=json"
    print(f"+ GET {base_url}{json_path}", flush=True)
    json_body, json_content_type = read_http(base_url, json_path)
    require(
        json_content_type.startswith("application/json"),
        f"HTTP API JSON: Content-Type 错误：{json_content_type!r}",
    )
    api_timeline = json.loads(json_body)
    validate_timeline(api_timeline, "HTTP API")
    markdown_path = f"/api/event-timeline?{api_parameters}&format=markdown"
    print(f"+ GET {base_url}{markdown_path}", flush=True)
    markdown_body, markdown_content_type = read_http(base_url, markdown_path)
    require(
        markdown_content_type.startswith("text/markdown"),
        f"HTTP API Markdown: Content-Type 错误：{markdown_content_type!r}",
    )
    require("# 事件时间线" in markdown_body, "HTTP API Markdown: 缺少时间线标题")
    require("匹配数量：8" in markdown_body, "HTTP API Markdown: 匹配总数错误")
    require(f"{api_log}:3 ★" in markdown_body, "HTTP API Markdown: 缺少非代表收藏日志")
    require(api_lines[2] in markdown_body, "HTTP API Markdown: 未保留收藏日志原文")
    print("HTTP format checks passed: JSON and Markdown payloads have matching content types and data.")

    verify_source_digests("follow append 前")
    appended_line = log_line("2026-12-16T10:00:50Z")
    with worker_log.open("a", encoding="utf-8") as worker_output:
        worker_output.write(appended_line + "\n")
    source_digests[worker_log] = hashlib.sha256(worker_log.read_bytes()).hexdigest()

    deadline = time.monotonic() + 15
    updated_timeline = None
    while time.monotonic() < deadline:
        updated_body, updated_content_type = read_http(base_url, json_path)
        require(
            updated_content_type.startswith("application/json"),
            f"HTTP follow API: Content-Type 错误：{updated_content_type!r}",
        )
        updated_timeline = json.loads(updated_body)
        if updated_timeline.get("matched_count") == 9:
            break
        time.sleep(0.2)
    require(
        updated_timeline is not None and updated_timeline.get("matched_count") == 9,
        f"HTTP follow API: 追加日志后匹配数量未从 8 增至 9：{updated_timeline!r}",
    )
    updated_events = updated_timeline.get("events", [])
    require(
        len(updated_events) == 2
        and [event.get("hit_count") for event in updated_events] == [5, 4]
        and updated_events[0].get("source_counts") == {str(api_log): 2, str(worker_log): 3}
        and updated_events[0].get("last_time") == "2026-12-16T10:00:50Z",
        f"HTTP follow API: 追加日志未更新对应时间桶：{updated_timeline!r}",
    )
    print("HTTP follow check passed: appending a matching worker row updates the timeline from 8 to 9 hits.")
finally:
    stop_server(server_process, server_output)
    verify_source_digests("smoke test 后")

print("Event timeline smoke test passed: CLI, HTTP formats, aggregation, filtering, bookmarked hits, follow updates, and expected fixture hashes.")
PY
