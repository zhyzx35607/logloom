#!/usr/bin/env python3
"""用仓内脱敏样例验证正式 CLI 能定位新增错误模式。"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def resolve_binary() -> Path:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, help="已构建的 logloom 二进制路径")
    arguments = parser.parse_args()
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    candidates = [arguments.bin] if arguments.bin else [
        target / "release" / "logloom",
        target / "debug" / "logloom",
    ]
    for candidate in candidates:
        binary = candidate.resolve()
        if binary.is_file() and os.access(binary, os.X_OK):
            return binary
    raise AssertionError("找不到可执行的 logloom；请先构建，或用 --bin 指定路径")


def smoke(binary: Path) -> None:
    before = Path("examples/error-diff/before.jsonl")
    after = Path("examples/error-diff/after.jsonl")
    command = [str(binary), "error-log-compare", str(before), str(after)]
    result = subprocess.run(
        command,
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        timeout=30,
        check=False,
    )
    if result.returncode != 0:
        raise AssertionError(f"正式 CLI 退出码为 {result.returncode}：\n{result.stderr}")

    expected = (
        "错误组变化：新增 1，消失 1，次数增加 1，次数减少 1，未变化 1",
        "[新增] [ERROR] paymenterror: 支付通道不可用",
        '发布后 examples/error-diff/after.jsonl:7 | {"timestamp":"2026-12-18T10:06:00Z",'
        '"level":"ERROR","service":"payments","message":"PaymentError: 支付通道不可用"}',
    )
    for fragment in expected:
        if fragment not in result.stdout:
            raise AssertionError(f"CLI 输出缺少预期内容 {fragment!r}：\n{result.stdout}")

    print(f"实际命令：{' '.join(command)}")
    print(result.stdout, end="" if result.stdout.endswith("\n") else "\n")
    print("新增错误模式端到端冒烟验证通过：PaymentError 位于 examples/error-diff/after.jsonl:7。")


def main() -> int:
    try:
        smoke(resolve_binary())
        return 0
    except (AssertionError, OSError, subprocess.SubprocessError) as error:
        print(f"新增错误模式冒烟验证失败：{error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
