#!/usr/bin/env python3
"""使用临时日志端到端验证 ``logloom trace`` 命令。"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
REQUEST_ID = "req-smoke-100"
TRACE_REQUEST_ID = "req-trace-smoke"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=__doc__,
        usage="%(prog)s [二进制路径] [--binary 二进制路径]",
    )
    parser.add_argument("binary", nargs="?", type=Path, help="logloom 可执行文件路径")
    parser.add_argument(
        "--binary",
        dest="binary_option",
        type=Path,
        help="指定 logloom 可执行文件路径",
    )
    return parser.parse_args()


def cargo_target_directory() -> Path | None:
    try:
        result = subprocess.run(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            cwd=ROOT,
            capture_output=True,
            encoding="utf-8",
            check=True,
        )
        target_directory = json.loads(result.stdout)["target_directory"]
    except (OSError, subprocess.CalledProcessError, ValueError, KeyError, TypeError):
        return None
    if isinstance(target_directory, str) and target_directory:
        return Path(target_directory)
    return None


def resolve_binary(args: argparse.Namespace) -> Path:
    if args.binary_option is not None and args.binary is not None:
        raise SystemExit("只能通过位置参数或 --binary 指定一次二进制路径")

    configured = args.binary_option or args.binary
    if configured is not None:
        candidates = [configured]
    else:
        candidates = [
            Path(value)
            for variable in ("LOGLOOM_BINARY", "LOGLOOM_BIN")
            if (value := os.environ.get(variable))
        ]
        target_directories = [
            directory
            for directory in (os.environ.get("CARGO_TARGET_DIR"), cargo_target_directory())
            if directory
        ] or ["target"]
        binary_name = "logloom.exe" if os.name == "nt" else "logloom"
        candidates.extend(
            ROOT / directory / profile / binary_name
            for directory in target_directories
            for profile in ("debug", "release")
        )

    candidates = [candidate.resolve() for candidate in candidates]
    for candidate in candidates:
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate

    searched = "、".join(str(candidate) for candidate in candidates)
    raise SystemExit(
        f"找不到可执行的 logloom 二进制文件（已查找：{searched}）。"
        "请传入二进制路径，或先构建 logloom。"
    )


def log_hashes(logs: tuple[Path, ...]) -> dict[Path, str]:
    return {log: hashlib.sha256(log.read_bytes()).hexdigest() for log in logs}


def run_request_trail(
    binary: Path,
    value: str,
    *logs: Path,
    json_output: bool = False,
) -> subprocess.CompletedProcess[str]:
    command = [str(binary), "request-trail", value, *(str(log) for log in logs)]
    if json_output:
        command.append("--json")
    return subprocess.run(
        command,
        cwd=ROOT,
        capture_output=True,
        encoding="utf-8",
        check=False,
    )


def require_success(result: subprocess.CompletedProcess[str], description: str) -> str:
    if result.returncode != 0:
        raise AssertionError(
            f"{description} 失败，退出码为 {result.returncode}\n"
            f"标准输出：\n{result.stdout}\n"
            f"标准错误：\n{result.stderr}"
        )
    return result.stdout


def assert_in(output: str, expected: str) -> None:
    if expected not in output:
        raise AssertionError(f"输出中缺少 {expected!r}：\n{output}")


def run_trace(binary: Path, request_id: str, *logs: Path, json_output: bool = False) -> str:
    command = [
        str(binary),
        "trace",
        "--request-id",
        request_id,
        "--field",
        "request_id",
    ]
    if json_output:
        command.append("--json")
    command.extend(str(log) for log in logs)

    before = log_hashes(logs)
    result = subprocess.run(
        command, cwd=ROOT, capture_output=True, encoding="utf-8", check=False
    )
    if log_hashes(logs) != before:
        raise AssertionError(f"请求 {request_id!r} 的输入日志 SHA-256 校验值发生变化")
    if result.returncode != 0:
        raise AssertionError(
            f"logloom trace 检查请求 {request_id!r} 失败，退出码为 {result.returncode}\n"
            f"标准输出：\n{result.stdout}\n"
            f"标准错误：\n{result.stderr}"
        )
    return result.stdout


def check_matching_output(output: str, logs: dict[Path, list[str]]) -> None:
    try:
        result = json.loads(output)
    except json.JSONDecodeError as error:
        raise AssertionError(f"命令输出不是有效 JSON：\n{output}") from error
    if not isinstance(result, dict) or result.get("request_id") != TRACE_REQUEST_ID:
        raise AssertionError(f"JSON 结果中的请求编号不正确：\n{output}")

    gateway, application = logs
    start = "2026-12-14T10:00:01Z"
    end = "2026-12-14T10:00:05Z"
    dated = [
        (gateway, 2, start, "gateway received", None),
        (application, 2, "2026-12-14T10:00:02Z", None, 1.0),
        (gateway, 1, "2026-12-14T10:00:03Z", "gateway response", 1.0),
        (application, 5, "2026-12-14T10:00:03Z", None, 0.0),
        (application, 1, end, None, 2.0),
    ]
    undated = [(application, 4, None, None, None)]
    fields = (
        "source",
        "line_number",
        "timestamp",
        "message",
        "raw",
        "interval_seconds",
    )
    for group, rows in (("events", dated), ("undated_events", undated)):
        expected = []
        for path, line_number, timestamp, message, interval in rows:
            raw = logs[path][line_number - 1]
            expected.append(
                (str(path), line_number, timestamp, message or raw, raw, interval)
            )
        try:
            actual = [tuple(event[field] for field in fields) for event in result[group]]
        except (KeyError, TypeError) as error:
            raise AssertionError(f"{group} 中的事件结构不正确：\n{output}") from error
        if actual != expected:
            raise AssertionError(
                f"{group} 与预期记录不符\n预期 {expected}\n实际 {actual}"
            )

    if result.get("observed_time_span") != {
        "start": start,
        "end": end,
        "duration_seconds": 4.0,
    }:
        raise AssertionError(f"观测时间跨度不正确：\n{output}")


def check_missing_output(output: str, missing_request_id: str) -> None:
    expected_lines = [
        f"请求字段：request_id = {missing_request_id}",
        "匹配记录：0 条",
        "没有找到字段和值都精确匹配的记录",
    ]
    for line in expected_lines:
        if line not in output:
            raise AssertionError(f"无匹配输出缺少预期内容 {line!r}：\n{output}")


def write_request_trail_logs(directory: Path) -> tuple[Path, Path]:
    directory.mkdir(parents=True, exist_ok=True)
    api_log = directory / "api.jsonl"
    worker_log = directory / "worker.log"
    api_log.write_text(
        "\n".join(
            [
                '{"timestamp":"2026-12-14T10:00:03Z","level":"INFO",'
                f'"request_id":"{REQUEST_ID}","msg":"api response"}}',
                '{"timestamp":"2026-12-14T10:00:01Z","level":"INFO",'
                f'"request_id":"{REQUEST_ID}","msg":"api received"}}',
                '{"timestamp":"2026-12-14T10:00:04Z","level":"ERROR",'
                f'"request_id":"{REQUEST_ID}0","msg":"near miss"}}',
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    worker_log.write_text(
        "\n".join(
            [
                f"2026-12-14T10:00:05Z INFO request_id={REQUEST_ID} worker finished",
                f"2026-12-14T10:00:02Z WARN request_id={REQUEST_ID} worker accepted",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    return api_log, worker_log


def check_request_trail_matching_output(
    output: str, api_log: Path, worker_log: Path
) -> None:
    result = json.loads(output)
    if result.get("request_id") != REQUEST_ID:
        raise AssertionError(f"request-trail JSON 中的请求编号不正确：\n{output}")

    events = result.get("events")
    if not isinstance(events, list) or len(events) != 4:
        raise AssertionError(f"request-trail 应返回四条有时间记录：\n{output}")
    if result.get("undated_events") != []:
        raise AssertionError(f"request-trail 不应返回无时间记录：\n{output}")

    expected_times = [
        "2026-12-14T10:00:01Z",
        "2026-12-14T10:00:02Z",
        "2026-12-14T10:00:03Z",
        "2026-12-14T10:00:05Z",
    ]
    actual_times = [event.get("timestamp") for event in events]
    if actual_times != expected_times:
        raise AssertionError(
            f"request-trail 时间线顺序不正确：\n预期 {expected_times}\n"
            f"实际 {actual_times}\n{output}"
        )

    expected_sources = [
        (str(api_log), 2),
        (str(worker_log), 2),
        (str(api_log), 1),
        (str(worker_log), 1),
    ]
    actual_sources = [(event.get("source"), event.get("line_number")) for event in events]
    if actual_sources != expected_sources:
        raise AssertionError(
            f"request-trail 来源行号不正确：\n预期 {expected_sources}\n"
            f"实际 {actual_sources}\n{output}"
        )

    if any(f"{REQUEST_ID}0" in event.get("raw", "") for event in events):
        raise AssertionError(f"request-trail 混入了相似请求编号：\n{output}")

    for event in events:
        if not event.get("raw"):
            raise AssertionError(f"request-trail 记录缺少原始日志内容：\n{output}")


def check_request_trail_missing_output(output: str) -> None:
    assert_in(output, f"请求编号：{REQUEST_ID}-missing")
    assert_in(output, "没有找到匹配日志")


def write_trace_logs(directory: Path) -> dict[Path, list[str]]:
    directory.mkdir(parents=True, exist_ok=True)
    logs = {
        directory / "gateway.log": [
            '{"timestamp":"2026-12-14T10:00:03Z","level":"INFO",'
            f'"request_id":"{TRACE_REQUEST_ID}","msg":"gateway response"}}',
            '{"timestamp":"2026-12-14T10:00:01Z","level":"INFO",'
            f'"request_id":"{TRACE_REQUEST_ID}","msg":"gateway received"}}',
            '{"timestamp":"2026-12-14T10:00:04Z","level":"INFO",'
            f'"request_id":"other","msg":"mentions request_id={TRACE_REQUEST_ID}"}}',
        ],
        directory / "application.log": [
            f"2026-12-14T10:00:05Z INFO request_id={TRACE_REQUEST_ID} application finished",
            f"2026-12-14T10:00:02Z WARN request_id={TRACE_REQUEST_ID} application accepted",
            f"2026-12-14T10:00:04Z INFO request_id={TRACE_REQUEST_ID}-0 near miss",
            f"level=WARN request_id={TRACE_REQUEST_ID} application event without timestamp",
            f"2026-12-14T10:00:03Z INFO request_id={TRACE_REQUEST_ID} application processing",
        ],
    }
    for path, lines in logs.items():
        path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return logs


def main() -> int:
    args = parse_args()
    binary = resolve_binary(args)

    with tempfile.TemporaryDirectory(prefix="logloom-trace-smoke-") as temporary_dir:
        temporary_path = Path(temporary_dir)
        legacy_api_log, legacy_worker_log = write_request_trail_logs(
            temporary_path / "request-trail"
        )
        matching_result = run_request_trail(
            binary,
            REQUEST_ID,
            legacy_worker_log,
            legacy_api_log,
            json_output=True,
        )
        matching_output = require_success(
            matching_result, "request-trail 匹配检查"
        )
        check_request_trail_matching_output(
            matching_output, legacy_api_log, legacy_worker_log
        )

        missing_result = run_request_trail(
            binary,
            f"{REQUEST_ID}-missing",
            legacy_worker_log,
            legacy_api_log,
        )
        missing_output = require_success(missing_result, "request-trail 无匹配检查")
        check_request_trail_missing_output(missing_output)

        logs = write_trace_logs(temporary_path / "trace")
        matching_output = run_trace(binary, TRACE_REQUEST_ID, *logs, json_output=True)
        check_matching_output(matching_output, logs)

        missing_request_id = f"{TRACE_REQUEST_ID}-missing"
        missing_output = run_trace(binary, missing_request_id, *logs)
        check_missing_output(missing_output, missing_request_id)

    print("请求追踪烟测通过")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError) as error:
        print(f"请求追踪烟测失败：{error}", file=sys.stderr)
        raise SystemExit(1)
