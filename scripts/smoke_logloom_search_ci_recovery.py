#!/usr/bin/env python3
"""使用临时日志验证真实命令行的关键词检索和上下文恢复。"""

from __future__ import annotations

import os
import shlex
import subprocess
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
if not TARGET_DIR.is_absolute():
    TARGET_DIR = ROOT / TARGET_DIR
BINARY_NAME = "logloom.exe" if os.name == "nt" else "logloom"
BINARY = TARGET_DIR / "release" / BINARY_NAME


def resolve_binary() -> Path:
    configured = os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN")
    binary = Path(configured).expanduser() if configured else BINARY
    if not binary.is_absolute():
        binary = ROOT / binary
    binary = binary.resolve()

    if not binary.is_file() or not os.access(binary, os.X_OK):
        if configured:
            raise AssertionError(f"指定的 Logloom 程序不可执行：{binary}")
        build = subprocess.run(
            ["cargo", "build", "--release", "--locked", "--manifest-path", str(ROOT / "Cargo.toml")],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if build.returncode != 0:
            raise AssertionError(
                f"发布构建失败，退出码为 {build.returncode}：\n"
                f"标准输出：\n{build.stdout}\n标准错误：\n{build.stderr}"
            )

    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise AssertionError(f"发布构建未生成可执行文件：{binary}")
    return binary


def run_search(binary: Path, log_file: Path, query: str, *, context: bool) -> subprocess.CompletedProcess[str]:
    arguments = [str(binary), str(log_file), "--query", query]
    if context:
        arguments.extend(["--before-context", "1", "--after-context", "1"])
    result = subprocess.run(
        arguments,
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    print(f"执行真实命令：{shlex.join(arguments)}")
    print(f"退出码：{result.returncode}")
    print("标准输出：")
    print(result.stdout, end="" if result.stdout.endswith("\n") else "\n")
    if result.stderr:
        print("标准错误：")
        print(result.stderr, end="" if result.stderr.endswith("\n") else "\n")
    return result


def require_success(result: subprocess.CompletedProcess[str], description: str) -> str:
    if result.returncode != 0 or result.stderr:
        raise AssertionError(
            f"{description}失败，退出码为 {result.returncode}：\n"
            f"标准输出：\n{result.stdout}\n标准错误：\n{result.stderr}"
        )
    return result.stdout


def main() -> None:
    binary = resolve_binary()
    temporary_parent = os.environ.get("TMPDIR")
    with tempfile.TemporaryDirectory(
        prefix="logloom-search-ci-recovery-", dir=temporary_parent
    ) as temporary_directory:
        log_file = Path(temporary_directory) / "recovery.jsonl"
        rows = [
            '{"level":"INFO","message":"request accepted"}',
            '{"level":"WARN","message":"retry scheduled"}',
            '{"level":"ERROR","message":"database connection failed"}',
            '{"level":"INFO","message":"recovery complete"}',
            '{"level":"DEBUG","message":"worker idle"}',
        ]
        log_file.write_text("\n".join(rows) + "\n", encoding="utf-8")
        original_bytes = log_file.read_bytes()

        matched = require_success(
            run_search(binary, log_file, "ERROR", context=True),
            "带上下文的错误关键词查询",
        )
        expected_match = [
            "关键词查询结果（1 条）：",
            f"{log_file}:2:   {rows[1]}",
            f"{log_file}:3: > {rows[2]}",
            f"{log_file}:4:   {rows[3]}",
        ]
        if matched.splitlines() != expected_match:
            raise AssertionError(
                f"错误命中或上下文输出不符合预期：\n预期：{expected_match!r}\n"
                f"实际：{matched.splitlines()!r}"
            )

        unmatched = require_success(
            run_search(binary, log_file, "NO-SUCH-LOGLOOM-MATCH", context=False),
            "无匹配关键词查询",
        )
        if unmatched != "关键词查询结果（0 条）：\n":
            raise AssertionError(f"无匹配查询输出不符合预期：{unmatched!r}")

        if log_file.read_bytes() != original_bytes:
            raise AssertionError(f"命令行检索修改了输入日志：{log_file}")

    print("日志关键词检索与上下文恢复烟测通过。")


if __name__ == "__main__":
    main()
