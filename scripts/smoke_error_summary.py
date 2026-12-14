#!/usr/bin/env python3
"""Run an end-to-end check for the ``logloom error-summary`` command.

The check uses short, temporary JSONL files so it exercises the real parser,
cross-file grouping, time and field filters, and both report writers.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
FROM_TIME = "2026-12-14T10:00:00Z"
TO_TIME = "2026-12-14T10:00:10Z"
ERROR_MESSAGE = "数据库连接池耗尽 request_id="
FATAL_MESSAGE = "下游服务不可用 request_id="


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "binary",
        nargs="?",
        type=Path,
        help="path to the logloom binary (defaults to LOGLOOM_BINARY or target/*/logloom)",
    )
    parser.add_argument(
        "--binary",
        dest="binary_option",
        type=Path,
        help="path to the logloom binary (alternative to the positional argument)",
    )
    return parser.parse_args()


def resolve_binary(args: argparse.Namespace) -> Path:
    configured = args.binary_option or args.binary
    if args.binary_option is not None and args.binary is not None:
        raise SystemExit("只能通过位置参数或 --binary 指定一次二进制路径")

    if configured is not None:
        candidates = [configured]
    elif os.environ.get("LOGLOOM_BINARY"):
        candidates = [Path(os.environ["LOGLOOM_BINARY"])]
    else:
        target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target_dir.is_absolute():
            target_dir = ROOT / target_dir
        binary_name = "logloom.exe" if os.name == "nt" else "logloom"
        candidates = [
            target_dir / "debug" / binary_name,
            target_dir / "release" / binary_name,
        ]

    for candidate in candidates:
        if not candidate.is_absolute():
            candidate = Path.cwd() / candidate
        candidate = candidate.resolve()
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate

    searched = ", ".join(str(candidate) for candidate in candidates)
    raise SystemExit(
        f"找不到可执行的 logloom 二进制文件（已查找：{searched}）。"
        "请先运行 cargo build，或传入二进制路径。"
    )


def write_logs(directory: Path) -> tuple[Path, Path]:
    """Create records before, on, inside, and after both time boundaries."""

    def record(timestamp: str, level: str, service: str, message: str, request_id: str) -> str:
        return json.dumps(
            {
                "timestamp": timestamp,
                "level": level,
                "service": service,
                "message": f"{message}{request_id}",
            },
            ensure_ascii=False,
        )

    api_lines = [
        record("2026-12-14T09:59:59Z", "ERROR", "api", ERROR_MESSAGE, "api-before"),
        record("2026-12-14T10:00:05Z", "ERROR", "api", ERROR_MESSAGE, "api-inside"),
        record(FROM_TIME, "ERROR", "api", ERROR_MESSAGE, "api-from"),
        record(TO_TIME, "FATAL", "api", FATAL_MESSAGE, "api-fatal"),
        record("2026-12-14T10:00:11Z", "ERROR", "api", ERROR_MESSAGE, "api-after"),
    ]
    worker_lines = [
        record("2026-12-14T09:59:59Z", "ERROR", "worker", ERROR_MESSAGE, "worker-before"),
        record(FROM_TIME, "ERROR", "worker", ERROR_MESSAGE, "worker-from"),
        record("2026-12-14T10:00:05Z", "ERROR", "worker", ERROR_MESSAGE, "worker-inside"),
        record(TO_TIME, "FATAL", "worker", FATAL_MESSAGE, "worker-fatal"),
        record("2026-12-14T10:00:11Z", "ERROR", "worker", ERROR_MESSAGE, "worker-after"),
    ]
    api_log = directory / "api.jsonl"
    worker_log = directory / "worker.jsonl"
    api_log.write_text("\n".join(api_lines) + "\n", encoding="utf-8")
    worker_log.write_text("\n".join(worker_lines) + "\n", encoding="utf-8")
    return api_log, worker_log


def run_report(
    binary: Path,
    logs: tuple[Path, Path],
    output: Path,
    *,
    report_format: str = "json",
    level: str | None = None,
    service: str | None = None,
) -> subprocess.CompletedProcess[str]:
    command = [str(binary), "error-summary", *(str(log) for log in logs)]
    command.extend(["--from", FROM_TIME, "--to", TO_TIME])
    if level is not None:
        command.extend(["--level", level])
    if service is not None:
        command.extend(["--service", service])
    command.extend(["--format", report_format, "--output", str(output)])
    return subprocess.run(
        command,
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )


def require_success(result: subprocess.CompletedProcess[str], description: str) -> None:
    if result.returncode != 0:
        raise AssertionError(
            f"{description} failed with exit code {result.returncode}:\n"
            f"command output:\n{result.stdout}\n{result.stderr}"
        )


def read_json_report(path: Path, description: str) -> dict[str, Any]:
    if not path.is_file():
        raise AssertionError(f"{description} did not create {path}")
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise AssertionError(f"could not read {description} JSON report {path}: {error}") from error
    if not isinstance(payload, dict):
        raise AssertionError(f"{description} JSON report should be an object: {payload!r}")
    groups = payload.get("groups")
    if not isinstance(groups, list):
        raise AssertionError(f"{description} JSON report has no groups list: {payload!r}")
    return payload


def find_group(payload: dict[str, Any], level: str, text: str) -> dict[str, Any]:
    matches = [
        group
        for group in payload["groups"]
        if isinstance(group, dict)
        and group.get("level") == level
        and text in str(group.get("message", ""))
    ]
    if len(matches) != 1:
        raise AssertionError(
            f"expected one {level} group containing {text!r}, found {len(matches)} in {payload!r}"
        )
    return matches[0]


def group_entries(group: dict[str, Any]) -> list[dict[str, Any]]:
    entries = group.get("entries")
    if not isinstance(entries, list) or not all(isinstance(entry, dict) for entry in entries):
        raise AssertionError(f"group does not expose serialized entries: {group!r}")
    return entries


def entry_service(entry: dict[str, Any]) -> str | None:
    direct = entry.get("service")
    if isinstance(direct, str):
        return direct
    fields = entry.get("fields")
    if isinstance(fields, dict):
        for key, value in fields.items():
            if str(key).lower() in {"service", "service.name"} and isinstance(value, str):
                return value
    return None


def entry_location(entry: dict[str, Any]) -> tuple[str, int]:
    source = entry.get("source")
    line_number = entry.get("line_number")
    if not isinstance(source, str) or not isinstance(line_number, int):
        raise AssertionError(f"entry is missing source and line metadata: {entry!r}")
    return Path(source).name, line_number


def assert_all_locations(
    group: dict[str, Any], expected: set[tuple[str, int]], description: str
) -> None:
    actual = {entry_location(entry) for entry in group_entries(group)}
    if actual != expected:
        raise AssertionError(f"{description}: expected locations {expected}, got {actual}")


def assert_group_count(group: dict[str, Any], expected: int, description: str) -> None:
    if group.get("count") != expected:
        raise AssertionError(f"{description}: expected count {expected}, got {group.get('count')!r}")
    entries = group_entries(group)
    if len(entries) != expected:
        raise AssertionError(f"{description}: expected {expected} entries, got {len(entries)}")


def assert_total(payload: dict[str, Any], expected: int, description: str) -> None:
    value = payload.get("total_entries")
    if value != expected:
        raise AssertionError(f"{description}: expected total_entries {expected}, got {value!r}")


def check_all_source_report(payload: dict[str, Any]) -> None:
    assert_total(payload, 6, "inclusive time range")
    error_group = find_group(payload, "ERROR", "数据库连接池耗尽")
    fatal_group = find_group(payload, "FATAL", "下游服务不可用")
    assert_group_count(error_group, 4, "cross-service ERROR group")
    assert_group_count(fatal_group, 2, "cross-service FATAL group")
    if error_group.get("first_timestamp") != FROM_TIME:
        raise AssertionError(
            f"ERROR group first timestamp should be chronological, got {error_group.get('first_timestamp')!r}"
        )
    if error_group.get("last_timestamp") != "2026-12-14T10:00:05Z":
        raise AssertionError(
            f"ERROR group last timestamp should be chronological, got {error_group.get('last_timestamp')!r}"
        )
    assert_all_locations(
        error_group,
        {("api.jsonl", 2), ("api.jsonl", 3), ("worker.jsonl", 2), ("worker.jsonl", 3)},
        "ERROR source and line locations",
    )
    assert_all_locations(
        fatal_group,
        {("api.jsonl", 4), ("worker.jsonl", 4)},
        "FATAL source and line locations",
    )
    services = {entry_service(entry) for entry in group_entries(error_group)}
    if services != {"api", "worker"}:
        raise AssertionError(f"cross-service group lost service fields: {services!r}")
    normalized = str(error_group.get("normalized_message", ""))
    if "<request_id>" not in normalized:
        raise AssertionError(f"request IDs were not normalized in group: {normalized!r}")


def check_level_report(payload: dict[str, Any]) -> None:
    assert_total(payload, 4, "ERROR level filter")
    if any(group.get("level") != "ERROR" for group in payload["groups"]):
        raise AssertionError(f"level filter returned a non-ERROR group: {payload!r}")
    error_group = find_group(payload, "ERROR", "数据库连接池耗尽")
    assert_group_count(error_group, 4, "ERROR level filter group")


def check_service_report(payload: dict[str, Any]) -> None:
    assert_total(payload, 3, "api service filter")
    if any(entry_service(entry) != "api" for group in payload["groups"] for entry in group_entries(group)):
        raise AssertionError(f"service filter returned a non-api entry: {payload!r}")
    error_group = find_group(payload, "ERROR", "数据库连接池耗尽")
    fatal_group = find_group(payload, "FATAL", "下游服务不可用")
    assert_group_count(error_group, 2, "api ERROR service filter group")
    assert_group_count(fatal_group, 1, "api FATAL service filter group")
    assert_all_locations(
        error_group,
        {("api.jsonl", 2), ("api.jsonl", 3)},
        "api ERROR service filter locations",
    )
    assert_all_locations(
        fatal_group,
        {("api.jsonl", 4)},
        "api FATAL service filter locations",
    )


def check_markdown(path: Path) -> None:
    if not path.is_file():
        raise AssertionError(f"Markdown report was not created at {path}")
    content = path.read_text(encoding="utf-8")
    for expected in (
        "数据库连接池耗尽",
        f"时间范围：{FROM_TIME} 至 {TO_TIME}（包含边界）",
        "级别：ERROR",
        "服务：api",
        f"首次出现时间：{FROM_TIME}",
        "最近出现时间：2026-12-14T10:00:05Z",
        "api.jsonl",
    ):
        if expected not in content:
            raise AssertionError(f"Markdown report is missing {expected!r}:\n{content}")
    has_api_line_two = any(
        len(columns := [column.strip() for column in line.strip().strip("|").split("|")]) >= 2
        and Path(columns[0]).name == "api.jsonl"
        and columns[1] == "2"
        for line in content.splitlines()
    )
    if not has_api_line_two:
        raise AssertionError(f"Markdown report is missing original location api.jsonl:2:\n{content}")
    if "worker.jsonl" in content:
        raise AssertionError(f"Markdown report ignored the --service api filter:\n{content}")


def main() -> int:
    binary = resolve_binary(parse_args())
    with tempfile.TemporaryDirectory(prefix="logloom-error-summary-smoke-") as temporary_dir:
        directory = Path(temporary_dir)
        logs = write_logs(directory)

        all_source_path = directory / "all-source.json"
        result = run_report(binary, logs, all_source_path)
        require_success(result, "all-source error-summary smoke check")
        check_all_source_report(read_json_report(all_source_path, "all-source"))
        print("PASS: boundary-inclusive cross-service grouping preserves Chinese messages and source lines")

        level_path = directory / "error-level.json"
        result = run_report(binary, logs, level_path, level="ERROR")
        require_success(result, "level-filter error-summary smoke check")
        check_level_report(read_json_report(level_path, "ERROR level"))
        print("PASS: --level ERROR keeps only the four in-range ERROR records")

        service_path = directory / "api-service.json"
        result = run_report(binary, logs, service_path, service="api")
        require_success(result, "service-filter error-summary smoke check")
        check_service_report(read_json_report(service_path, "api service"))
        print("PASS: --service api isolates API groups and locations")

        markdown_path = directory / "summary.md"
        result = run_report(
            binary,
            logs,
            markdown_path,
            report_format="markdown",
            level="ERROR",
            service="api",
        )
        require_success(result, "Markdown error-summary smoke check")
        check_markdown(markdown_path)
        print("PASS: Markdown output contains Chinese messages and original source locations")

    print("error-summary smoke check passed")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"error-summary smoke check failed: {error}", file=sys.stderr)
        raise SystemExit(1)
