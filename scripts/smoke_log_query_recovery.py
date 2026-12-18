#!/usr/bin/env python3
"""验证普通命令行、错误事件和 JSONL 导出的关键词筛选。"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import tempfile
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
QUERY = "QUERY-RECOVERY DATABASE"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="logloom 可执行文件路径")
    parser.add_argument(
        "--binary",
        dest="binary_option",
        type=Path,
        help="指定 logloom 可执行文件路径（与位置参数二选一）",
    )
    return parser.parse_args()


def resolve_binary(args: argparse.Namespace) -> Path:
    if args.binary is not None and args.binary_option is not None:
        raise SystemExit("指定 logloom 可执行文件时，请在位置参数与 --binary 之间二选一。")

    configured = args.binary_option or args.binary
    if configured is not None:
        candidates = [configured]
    elif os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN"):
        candidates = [Path(os.environ.get("LOGLOOM_BINARY") or os.environ["LOGLOOM_BIN"])]
    else:
        target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target_dir.is_absolute():
            target_dir = ROOT / target_dir
        binary_name = "logloom.exe" if os.name == "nt" else "logloom"
        candidates = [target_dir / "debug" / binary_name, target_dir / "release" / binary_name]

    for candidate in candidates:
        candidate = candidate.resolve() if candidate.is_absolute() else (Path.cwd() / candidate).resolve()
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate

    searched = ", ".join(str(candidate) for candidate in candidates)
    raise SystemExit(f"找不到可执行的 logloom 文件（已查找：{searched}）。请先构建或指定路径。")


def run_command(
    binary: Path,
    *arguments: str,
    stdin: str | None = None,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(binary), *arguments],
        cwd=ROOT,
        capture_output=True,
        text=True,
        input=stdin,
        check=False,
    )


def require_success(result: subprocess.CompletedProcess[str], description: str) -> str:
    if result.returncode != 0:
        raise AssertionError(
            f"{description}失败，退出码为 {result.returncode}：\n"
            f"标准输出：\n{result.stdout}\n标准错误：\n{result.stderr}"
        )
    return result.stdout


def write_logs(directory: Path) -> tuple[Path, Path, dict[Path, list[str]]]:
    def record(level: str, message: str, service: str) -> str:
        return json.dumps(
            {"level": level, "message": message, "service": service},
            ensure_ascii=False,
            separators=(",", ":"),
        )

    api_log = directory / "api.jsonl"
    worker_log = directory / "worker.jsonl"
    rows = {
        api_log: [
            record("ERROR", "Query-Recovery database connection failed", "api"),
            record("INFO", "query-recovery database info-only", "api"),
            record("ERROR", "database cache failed without recovery token", "api"),
            record("ERROR", "query network timeout without database", "api"),
            record("FATAL", "query-recovery DATABASE unavailable", "api"),
            record("ERROR", "QUERY-RECOVERY first-term-only", "api"),
        ],
        worker_log: [
            record("ERROR", "QUERY-RECOVERY database pool exhausted", "worker"),
        ],
    }
    for path, lines in rows.items():
        path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return api_log, worker_log, rows


def read_json_output(result: subprocess.CompletedProcess[str], description: str) -> dict[str, Any]:
    output = require_success(result, description)
    try:
        payload = json.loads(output)
    except json.JSONDecodeError as error:
        raise AssertionError(f"{description}未返回有效 JSON：{output!r}") from error
    if not isinstance(payload, dict):
        raise AssertionError(f"{description}应返回 JSON 对象：{payload!r}")
    return payload


def check_cli_query(binary: Path, logs: tuple[Path, Path], rows: dict[Path, list[str]]) -> None:
    help_output = require_success(run_command(binary, "--help"), "命令行帮助")
    if "-q, --query <关键词>" not in help_output:
        raise AssertionError(f"命令行帮助未说明关键词查询：{help_output!r}")
    invalid_context = run_command(binary, "--context-before", "1")
    if invalid_context.returncode == 0 or "上下文选项需要搭配 --query、--level、--from 或 --to 筛选条件" not in invalid_context.stderr:
        raise AssertionError(f"上下文筛选错误提示未列出关键词查询选项：{invalid_context.stderr!r}")

    result = run_command(binary, "--query", QUERY, *(str(path) for path in logs))
    output = require_success(result, "普通命令行关键词查询")
    expected = [
        (logs[0], 1),
        (logs[0], 2),
        (logs[0], 5),
        (logs[1], 1),
    ]
    expected_lines = [
        f"{path}:{line_number}: {rows[path][line_number - 1]}"
        for path, line_number in expected
    ]
    actual_lines = output.splitlines()[1:]
    if not output.startswith("关键词查询结果（4 条）：\n") or actual_lines != expected_lines:
        raise AssertionError(
            f"普通命令行查询返回的来源、行号或原始记录不符合预期：{output!r}"
        )

    stdin = "\n".join(rows[logs[0]]) + "\n"
    piped = require_success(
        run_command(binary, "-", "--关键词", QUERY, stdin=stdin),
        "标准输入关键词查询",
    )
    expected_stdin = [
        f"stdin:{line_number}: {rows[logs[0]][line_number - 1]}"
        for line_number in (1, 2, 5)
    ]
    if piped.splitlines() != ["关键词查询结果（3 条）：", *expected_stdin]:
        raise AssertionError(f"标准输入查询未保留预期的原文和行号：{piped!r}")

    empty = require_success(
        run_command(binary, "--query", "log-query-recovery-no-match", *(str(path) for path in logs)),
        "无命中命令行查询",
    )
    if empty != "关键词查询结果（0 条）：\n":
        raise AssertionError(f"无命中命令行查询应返回空结果：{empty!r}")


def check_error_events(binary: Path, logs: tuple[Path, Path], rows: dict[Path, list[str]]) -> None:
    result = run_command(
        binary,
        "error-events",
        *(str(path) for path in logs),
        "--query",
        QUERY,
        "--json",
    )
    payload = read_json_output(result, "错误事件关键词查询")
    events = payload.get("events")
    if payload.get("total") != 3 or not isinstance(events, list) or len(events) != 3:
        raise AssertionError(f"错误事件查询应返回 3 条匹配记录：{payload!r}")

    expected = [
        (logs[0], 1, "ERROR"),
        (logs[0], 5, "FATAL"),
        (logs[1], 1, "ERROR"),
    ]
    actual = [
        (event.get("source"), event.get("start_line"), event.get("level"))
        for event in events
        if isinstance(event, dict)
    ]
    expected_locations = [(str(path), line, level) for path, line, level in expected]
    if actual != expected_locations:
        raise AssertionError(
            f"错误事件返回的来源、行号、级别或顺序不符合预期：{actual!r}"
        )
    for event, (path, line_number, _) in zip(events, expected, strict=True):
        if event.get("end_line") != line_number or event.get("raw") != rows[path][line_number - 1]:
            raise AssertionError(f"错误事件未保留原始行号或原始内容：{event!r}")

    empty = read_json_output(
        run_command(
            binary,
            "error-events",
            *(str(path) for path in logs),
            "--query",
            "log-query-recovery-no-match",
            "--json",
        ),
        "无命中错误事件查询",
    )
    if empty.get("total") != 0 or empty.get("events") != []:
        raise AssertionError(f"无命中错误事件查询应返回空结果：{empty!r}")


def check_jsonl_export(
    binary: Path,
    logs: tuple[Path, Path],
    rows: dict[Path, list[str]],
    directory: Path,
) -> None:
    output_path = directory / "query-results.jsonl"
    result = run_command(
        binary,
        "export",
        *(str(path) for path in logs),
        "--format",
        "jsonl",
        "--output",
        str(output_path),
        "--query",
        QUERY,
    )
    output = require_success(result, "JSONL 导出关键词查询")
    if "命中 4 条" not in output:
        raise AssertionError(f"JSONL 导出应报告命中 4 条：{output!r}")

    exported = [
        json.loads(line)
        for line in output_path.read_text(encoding="utf-8").splitlines()
    ]
    expected = [
        (logs[0], 1),
        (logs[0], 2),
        (logs[0], 5),
        (logs[1], 1),
    ]
    actual = [(entry.get("source"), entry.get("line_number")) for entry in exported]
    expected_locations = [(str(path), line) for path, line in expected]
    if actual != expected_locations:
        raise AssertionError(f"JSONL 导出返回的匹配记录或顺序不符合预期：{actual!r}")
    for entry, (path, line_number) in zip(exported, expected, strict=True):
        if entry.get("raw") != rows[path][line_number - 1]:
            raise AssertionError(f"JSONL 导出未保留原始日志内容：{entry!r}")

    empty_output_path = directory / "query-empty.jsonl"
    empty_result = run_command(
        binary,
        "export",
        *(str(path) for path in logs),
        "--format",
        "jsonl",
        "--output",
        str(empty_output_path),
        "--query",
        "log-query-recovery-no-match",
    )
    empty_output = require_success(empty_result, "无命中 JSONL 导出查询")
    if "没有匹配的日志" not in empty_output or empty_output_path.read_bytes() != b"":
        raise AssertionError(
            f"无命中 JSONL 查询应生成空导出文件：{empty_output!r}"
        )


def main() -> int:
    binary = resolve_binary(parse_args())
    with tempfile.TemporaryDirectory(prefix="logloom-query-recovery-") as temporary_dir:
        directory = Path(temporary_dir)
        api_log, worker_log, rows = write_logs(directory)
        logs = (api_log, worker_log)
        check_cli_query(binary, logs, rows)
        check_error_events(binary, logs, rows)
        check_jsonl_export(binary, logs, rows, directory)
    print("日志查询恢复冒烟验证通过：文件与标准输入查询、错误事件和 JSONL 导出均保留预期原文及行号。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
