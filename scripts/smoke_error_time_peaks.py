#!/usr/bin/env python3
"""Build Logloom and smoke-test real error-time peak output with temporary logs."""

from __future__ import annotations

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Sequence


ROOT = Path(__file__).resolve().parents[1]
DAY = "2026-12-19"
BUCKET_PATTERN = re.compile(
    r"(?P<timestamp>\S+)\s+\|\s+(?P<count>\d+) 条\s+\|\s+代表来源：(?P<source>.+):(?P<line>\d+)"
)


def run_checked(command: Sequence[str], *, cwd: Path) -> subprocess.CompletedProcess[str]:
    print(f"+ {shlex.join(command)}", flush=True)
    try:
        result = subprocess.run(
            command,
            cwd=cwd,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise AssertionError(f"无法执行命令 {command[0]!r}: {error}") from error
    if result.returncode != 0:
        raise AssertionError(
            f"命令以退出码 {result.returncode} 失败：{shlex.join(command)}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result


def build_binary(configured_binary: Path | None = None) -> Path:
    if configured_binary is not None:
        binary = configured_binary.resolve()
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise AssertionError(f"指定的 Logloom 可执行文件不可用：{binary}")
        return binary

    run_checked(["cargo", "build", "--locked", "--bin", "logloom"], cwd=ROOT)
    configured_target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    target_directory = (
        configured_target if configured_target.is_absolute() else ROOT / configured_target
    )
    binary_name = "logloom.exe" if os.name == "nt" else "logloom"
    binary = target_directory / "debug" / binary_name
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise AssertionError(f"cargo build 成功但找不到可执行文件：{binary}")
    return binary.resolve()


def json_line(timestamp: str | None, level: str, message: str) -> str:
    record: dict[str, str] = {"level": level, "message": message}
    if timestamp is not None:
        record["timestamp"] = timestamp
    return json.dumps(record, ensure_ascii=False, separators=(",", ":"))


def write_logs(directory: Path) -> tuple[Path, Path, Path]:
    api_path = directory / "api.jsonl"
    worker_path = directory / "worker.jsonl"
    non_errors_path = directory / "non-errors.jsonl"
    api_lines = [
        json_line(f"{DAY}T10:00:00Z", "ERROR", "minute boundary start"),
        json_line(f"{DAY}T10:00:59Z", "ERROR", "minute boundary end"),
        json_line(f"{DAY}T10:01:00Z", "CRITICAL", "next minute boundary"),
        json_line(f"{DAY}T10:00:15Z", "WARN", "ignored warning"),
        json_line("not-a-time", "ERROR", "invalid timestamp error"),
        json_line(f"{DAY}T10:04:59Z", "ERROR", "before five-minute boundary"),
        json_line(f"{DAY}T10:05:00Z", "FATAL", "five-minute boundary start"),
        json_line(f"{DAY}T10:05:30Z", "INFO", "ignored info"),
    ]
    worker_lines = [
        json_line(f"{DAY}T10:00:30Z", "ERROR", "cross-file minute bucket"),
        json_line(f"{DAY}T10:02:10Z", "ERROR", "two-minute bucket first"),
        json_line(f"{DAY}T10:02:40Z", "ERROR", "two-minute bucket second"),
        json_line(f"{DAY}T10:05:20Z", "ERROR", "after five-minute boundary"),
        json_line(f"{DAY}T10:05:59Z", "ERROR", "five-minute bucket end"),
        json_line(None, "ERROR", "missing timestamp error"),
        json_line(f"{DAY}T10:03:00Z", "DEBUG", "ignored debug"),
    ]
    non_error_lines = [
        json_line(f"{DAY}T10:00:00Z", "INFO", "only informational records"),
        json_line(f"{DAY}T10:01:00Z", "WARN", "only warning records"),
    ]
    for path, lines in (
        (api_path, api_lines),
        (worker_path, worker_lines),
        (non_errors_path, non_error_lines),
    ):
        path.write_bytes(("\n".join(lines) + "\n").encode("utf-8"))
    return api_path, worker_path, non_errors_path


def assert_summary(output: str, *, total: int, valid: int, invalid: int) -> None:
    expected_lines = (
        f"错误记录总数：{total}",
        f"有效时间错误记录：{valid}",
        f"无有效时间错误记录：{invalid}",
    )
    for expected in expected_lines:
        if expected not in output.splitlines():
            raise AssertionError(f"输出缺少统计行 {expected!r}：\n{output}")


def extract_bucket_rows(output: str) -> list[tuple[str, int, str, int]]:
    rows: list[tuple[str, int, str, int]] = []
    for line in output.splitlines():
        match = BUCKET_PATTERN.search(line)
        if match:
            rows.append(
                (
                    match.group("timestamp"),
                    int(match.group("count")),
                    match.group("source"),
                    int(match.group("line")),
                )
            )
    return rows


def assert_peak_rows(
    output: str,
    granularity: str,
    expected: Sequence[tuple[str, int, Path, int]],
) -> None:
    heading = f"错误高峰（{granularity}，UTC 固定窗口）："
    if heading not in output.splitlines():
        raise AssertionError(f"输出缺少标题 {heading!r}：\n{output}")
    actual = extract_bucket_rows(output)
    normalized = [
        (timestamp, count, Path(source), line_number)
        for timestamp, count, source, line_number in actual
    ]
    expected_normalized = [
        (timestamp, count, source.resolve(), line_number)
        for timestamp, count, source, line_number in expected
    ]
    if len(normalized) != len(expected_normalized):
        raise AssertionError(f"{granularity} 桶行数量错误：期望 {expected_normalized!r}，实际 {actual!r}\n{output}")
    for observed, (expected_minute, expected_count, expected_source, expected_line) in zip(
        normalized, expected_normalized, strict=True
    ):
        timestamp, count, source, line_number = observed
        if (
            not timestamp.startswith(expected_minute)
            or count != expected_count
            or source != expected_source
            or line_number != expected_line
        ):
            raise AssertionError(
                f"{granularity} 桶行或排序错误：期望以 {expected_minute} 开始、"
                f"{expected_count} 条、来源 {expected_source}:{expected_line}；实际 {observed!r}\n{output}"
            )


def run_peaks(binary: Path, granularity: str, files: Sequence[Path]) -> str:
    command = [str(binary), "peaks", "--granularity", granularity, *(str(path) for path in files)]
    return run_checked(command, cwd=ROOT).stdout


def verify_unchanged(original_bytes: dict[Path, bytes]) -> None:
    for path, original in original_bytes.items():
        current = path.read_bytes()
        if current != original:
            raise AssertionError(f"Logloom 修改了输入日志字节：{path}")


def main() -> int:
    parser = argparse.ArgumentParser(description="使用真实 Logloom CLI 验证错误高峰统计。")
    parser.add_argument("--binary", type=Path, help="使用已构建的 Logloom 可执行文件")
    arguments = parser.parse_args()
    binary = build_binary(arguments.binary)
    with tempfile.TemporaryDirectory(prefix="logloom-error-time-peaks-") as temporary_directory:
        directory = Path(temporary_directory)
        api_path, worker_path, non_errors_path = write_logs(directory)
        files = (api_path.resolve(), worker_path.resolve())
        original_bytes = {
            path: path.read_bytes() for path in (api_path, worker_path, non_errors_path)
        }

        one_minute = run_peaks(binary, "1m", files)
        assert_summary(one_minute, total=12, valid=10, invalid=2)
        assert_peak_rows(
            one_minute,
            "1m",
            [
                (f"{DAY}T10:00:00", 3, api_path, 1),
                (f"{DAY}T10:05:00", 3, api_path, 7),
                (f"{DAY}T10:02:00", 2, worker_path, 2),
                (f"{DAY}T10:01:00", 1, api_path, 3),
                (f"{DAY}T10:04:00", 1, api_path, 6),
            ],
        )
        verify_unchanged(original_bytes)

        five_minutes = run_peaks(binary, "5m", files)
        assert_summary(five_minutes, total=12, valid=10, invalid=2)
        assert_peak_rows(
            five_minutes,
            "5m",
            [
                (f"{DAY}T10:00:00", 7, api_path, 1),
                (f"{DAY}T10:05:00", 3, api_path, 7),
            ],
        )
        verify_unchanged(original_bytes)

        no_errors = run_peaks(binary, "1m", (non_errors_path.resolve(),))
        assert_summary(no_errors, total=0, valid=0, invalid=0)
        if "未发现 ERROR、FATAL 或 CRITICAL 记录。" not in no_errors:
            raise AssertionError(f"无错误日志未显示空结果提示：\n{no_errors}")
        if extract_bucket_rows(no_errors):
            raise AssertionError(f"无错误日志不应包含峰值桶行：\n{no_errors}")
        verify_unchanged(original_bytes)

    print("通过：真实 peaks 二进制覆盖 1m/5m 边界、跨文件计数与排序、来源、无效时间、级别筛选和输入字节不变。")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, subprocess.SubprocessError) as error:
        print(f"失败：{error}", file=sys.stderr)
        raise SystemExit(1) from error
