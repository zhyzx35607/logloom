#!/usr/bin/env python3
"""构建 Logloom，并通过正式 CLI 验证关键词错误上下文查询。"""

from __future__ import annotations

import argparse
import os
import shlex
import subprocess
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
QUERY = "synthetic recovery marker"
NO_MATCH_QUERY = "synthetic value that is not present"
LOG_LINES = [
    '{"timestamp":"2026-12-22T08:00:00Z","level":"INFO","service":"api","message":"request accepted"}',
    '{"timestamp":"2026-12-22T08:00:01Z","level":"WARN","service":"database","message":"connection pool near capacity"}',
    '{"timestamp":"2026-12-22T08:00:02Z","level":"ERROR","service":"database","message":"synthetic recovery marker: connection pool exhausted"}',
    '{"timestamp":"2026-12-22T08:00:03Z","level":"INFO","service":"database","message":"retry scheduled"}',
    '{"timestamp":"2026-12-22T08:00:04Z","level":"INFO","service":"api","message":"request completed"}',
]


def run_and_report(command: list[str]) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        command,
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    print(f"$ {shlex.join(command)}")
    print(f"exit code: {result.returncode}")
    print("stdout:")
    print(result.stdout, end="" if result.stdout.endswith("\n") else "\n")
    if not result.stdout:
        print("(empty)")
    print("stderr:")
    print(result.stderr, end="" if result.stderr.endswith("\n") else "\n")
    if not result.stderr:
        print("(empty)")
    return result


def resolve_binary(configured: Path | None) -> Path:
    if configured is not None:
        candidates = [configured]
    elif os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN"):
        candidates = [Path(os.environ.get("LOGLOOM_BINARY") or os.environ["LOGLOOM_BIN"])]
    else:
        target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target_dir.is_absolute():
            target_dir = ROOT / target_dir
        binary_name = "logloom.exe" if os.name == "nt" else "logloom"
        candidates = [target_dir / "debug" / binary_name]

    for candidate in candidates:
        if not candidate.is_absolute():
            candidate = Path.cwd() / candidate
        candidate = candidate.resolve()
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate

    searched = ", ".join(str(candidate) for candidate in candidates)
    raise SystemExit(f"未找到可执行的 Logloom 二进制文件（已查找：{searched}）。")


def require_success(
    result: subprocess.CompletedProcess[str], description: str
) -> None:
    if result.returncode != 0:
        raise SystemExit(f"{description}失败，退出码：{result.returncode}。")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="Logloom 可执行文件路径")
    args = parser.parse_args()

    build = run_and_report(
        [
            "cargo",
            "build",
            "--locked",
            "--manifest-path",
            str(ROOT / "Cargo.toml"),
            "--bin",
            "logloom",
        ]
    )
    require_success(build, "Logloom 构建")
    binary = resolve_binary(args.binary)

    with tempfile.TemporaryDirectory(prefix="logloom-ci-recovery-") as temporary_dir:
        log_file = Path(temporary_dir) / "sanitized-service.jsonl"
        log_file.write_text("\n".join(LOG_LINES) + "\n", encoding="utf-8")

        query_command = [
            str(binary),
            "error-context",
            str(log_file),
            "--query",
            QUERY,
            "--before",
            "2",
            "--after",
            "1",
        ]
        query_result = run_and_report(query_command)
        require_success(query_result, "关键词与上下文查询")

        expected_query_output = [
            "错误上下文（1 条命中）：",
            f"{log_file}:1:   {LOG_LINES[0]}",
            f"{log_file}:2:   {LOG_LINES[1]}",
            f"{log_file}:3: > {LOG_LINES[2]}",
            f"{log_file}:4:   {LOG_LINES[3]}",
        ]
        if query_result.stdout.splitlines() != expected_query_output or query_result.stderr:
            raise AssertionError(
                "关键词上下文查询输出不符合预期；"
                f"预期标准输出：{expected_query_output!r}；"
                f"实际标准输出：{query_result.stdout!r}；"
                f"实际标准错误：{query_result.stderr!r}"
            )

        no_match_command = [
            str(binary),
            "error-context",
            str(log_file),
            "--query",
            NO_MATCH_QUERY,
            "--before",
            "2",
            "--after",
            "1",
        ]
        no_match_result = run_and_report(no_match_command)
        require_success(no_match_result, "无匹配查询")
        expected_no_match_output = "没有找到符合条件的 ERROR、FATAL 或 CRITICAL 日志。\n"
        if no_match_result.stdout != expected_no_match_output or no_match_result.stderr:
            raise AssertionError(
                "无匹配查询输出不符合预期；"
                f"预期标准输出：{expected_no_match_output!r}；"
                f"实际标准输出：{no_match_result.stdout!r}；"
                f"实际标准错误：{no_match_result.stderr!r}"
            )

    print("Logloom 日志查询恢复烟测通过。")


if __name__ == "__main__":
    main()
