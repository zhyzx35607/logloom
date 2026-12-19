#!/usr/bin/env python3
"""Build Logloom and verify the time-window-context CLI with temporary logs."""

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
FROM = "2026-12-19T10:00:01Z"
TO = "2026-12-19T10:00:05Z"


def run_checked(command: Sequence[str]) -> subprocess.CompletedProcess[str]:
    print(f"+ {shlex.join(command)}", flush=True)
    try:
        result = subprocess.run(
            command,
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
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


def target_directory() -> Path:
    configured = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    return configured if configured.is_absolute() else ROOT / configured


def build_binary(configured_binary: Path | None = None) -> Path:
    binary_name = "logloom.exe" if os.name == "nt" else "logloom"
    if configured_binary is not None:
        binary = configured_binary
        if not binary.is_absolute():
            binary = ROOT / binary
        binary = binary.resolve()
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise AssertionError(f"指定的 Logloom 可执行文件不可用：{binary}")
        return binary

    binary = target_directory() / "debug" / binary_name
    if binary.is_file() and os.access(binary, os.X_OK):
        return binary.resolve()

    run_checked(["cargo", "build", "--locked", "--bin", "logloom"])
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise AssertionError(f"cargo build 成功但找不到可执行文件：{binary}")
    return binary.resolve()


def json_line(timestamp: str, marker: str) -> str:
    record = {
        "timestamp": timestamp,
        "level": "INFO",
        "message": marker,
    }
    return json.dumps(record, ensure_ascii=False, separators=(",", ":"))


def write_fixtures(directory: Path) -> tuple[Path, Path, dict[str, tuple[Path, int, str]]]:
    api_path = directory / "api.jsonl"
    worker_path = directory / "worker.jsonl"
    fixtures = {
        api_path: [
            ("2026-12-19T09:59:59Z", "API_BEFORE_CONTEXT"),
            (FROM, "API_FROM_BOUNDARY"),
            ("2026-12-19T10:00:03Z", "API_MIDDLE_EVENT"),
            ("2026-12-19T10:00:06Z", "API_AFTER_CONTEXT"),
            ("2026-12-19T10:00:10Z", "API_OUTSIDE_AFTER"),
        ],
        worker_path: [
            ("2026-12-19T10:00:00Z", "WORKER_BEFORE_CONTEXT"),
            (TO, "WORKER_TO_BOUNDARY"),
            ("2026-12-19T10:00:07Z", "WORKER_AFTER_CONTEXT"),
            ("2026-12-19T10:00:11Z", "WORKER_OUTSIDE_AFTER"),
        ],
    }
    expected: dict[str, tuple[Path, int, str]] = {}
    for path, entries in fixtures.items():
        lines = [json_line(timestamp, marker) for timestamp, marker in entries]
        path.write_bytes(("\n".join(lines) + "\n").encode("utf-8"))
        for line_number, raw_line in enumerate(lines, start=1):
            marker = json.loads(raw_line)["message"]
            expected[marker] = (path.resolve(), line_number, raw_line)
    return api_path.resolve(), worker_path.resolve(), expected


def assert_markdown_window(markdown: str) -> None:
    if FROM not in markdown or TO not in markdown:
        raise AssertionError(f"Markdown 未记录请求的起止时间 {FROM!r}–{TO!r}。")
    if not re.search(r"时间.{0,8}范围|时间.{0,8}窗口|window|time range", markdown, re.IGNORECASE):
        raise AssertionError("Markdown 未呈现时间窗口说明。")


def assert_source_and_line(
    markdown: str,
    marker: str,
    source: Path,
    line_number: int,
) -> None:
    marker_position = markdown.find(marker)
    if marker_position < 0:
        raise AssertionError(f"Markdown 缺少原始日志内容 {marker!r}。")
    location_context = markdown[max(0, marker_position - 500) : marker_position]
    if str(source) not in location_context:
        raise AssertionError(f"Markdown 未在 {marker!r} 附近记录来源路径 {source}。")
    if not re.search(rf"(?<!\d){line_number}(?!\d)", location_context):
        raise AssertionError(f"Markdown 未在 {marker!r} 附近记录原始行号 {line_number}。")


def verify_unchanged(original_bytes: dict[Path, bytes]) -> None:
    for path, original in original_bytes.items():
        if path.read_bytes() != original:
            raise AssertionError(f"Logloom 修改了输入日志字节：{path}")


def run_smoke(binary: Path) -> None:
    with tempfile.TemporaryDirectory(prefix="logloom-time-window-context-") as temporary_directory:
        directory = Path(temporary_directory)
        api_path, worker_path, expected = write_fixtures(directory)
        output_path = directory / "window-context.md"
        original_bytes = {path: path.read_bytes() for path in (api_path, worker_path)}
        command = [
            str(binary),
            "time-window-context",
            str(api_path),
            str(worker_path),
            "--from",
            FROM,
            "--to",
            TO,
            "--before",
            "1",
            "--after",
            "1",
            "--output",
            str(output_path),
        ]
        run_checked(command)
        if not output_path.is_file():
            raise AssertionError(f"CLI 未生成 Markdown 报告：{output_path}")
        markdown = output_path.read_text(encoding="utf-8")
        assert_markdown_window(markdown)

        ordered_markers = [
            "API_BEFORE_CONTEXT",
            "WORKER_BEFORE_CONTEXT",
            "API_FROM_BOUNDARY",
            "API_MIDDLE_EVENT",
            "WORKER_TO_BOUNDARY",
            "API_AFTER_CONTEXT",
            "WORKER_AFTER_CONTEXT",
        ]
        positions = []
        for marker in ordered_markers:
            source, line_number, raw_line = expected[marker]
            if raw_line not in markdown:
                raise AssertionError(f"Markdown 未保留原始日志内容 {raw_line!r}。")
            assert_source_and_line(markdown, marker, source, line_number)
            positions.append(markdown.index(marker))
        if positions != sorted(positions):
            raise AssertionError(f"跨文件日志未按时间排序：{ordered_markers!r}")
        for marker in ("API_OUTSIDE_AFTER", "WORKER_OUTSIDE_AFTER"):
            if marker in markdown:
                raise AssertionError(f"超出时间窗口且非上下文的记录不应出现：{marker}")
        verify_unchanged(original_bytes)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", "--binary", dest="binary", type=Path, help="使用已构建的 Logloom 可执行文件")
    arguments = parser.parse_args()
    binary = build_binary(arguments.binary)
    run_smoke(binary)
    print("通过：真实 time-window-context CLI 覆盖包含边界、跨文件时间排序、来源/行号、上下文、Markdown 和输入字节不变。")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, subprocess.SubprocessError) as error:
        print(f"失败：{error}", file=sys.stderr)
        raise SystemExit(1) from error
