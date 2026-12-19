#!/usr/bin/env python3

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


def find_binary(repo_root: Path) -> Path:
    configured_binary = os.environ.get("LOGLOOM_BIN")
    if configured_binary:
        binary = Path(configured_binary)
        if not binary.is_absolute():
            binary = repo_root / binary
        candidates = [binary]
    else:
        target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target_dir.is_absolute():
            target_dir = repo_root / target_dir
        candidates = [target_dir / "release" / "logloom"]

    for candidate in candidates:
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate

    searched = "、".join(str(candidate) for candidate in candidates)
    raise SystemExit(f"找不到可执行的 Logloom 发布程序（已查找：{searched}）。请先运行 cargo build --release --locked。")


def main() -> None:
    repo_root = Path(__file__).resolve().parent.parent
    binary = find_binary(repo_root)
    expected_rows = [
        {
            "timestamp": "2026-12-16T10:00:00Z",
            "level": "INFO",
            "service": "payments-api",
            "request_id": "req-pay-1",
            "message": "request accepted",
        },
        {
            "timestamp": "2026-12-16T10:01:00Z",
            "level": "ERROR",
            "service": "identity",
            "request_id": "req-auth",
            "message": "payments token rejected",
        },
        {
            "timestamp": "2026-12-16T10:02:00Z",
            "level": "WARN",
            "service": "payments-worker",
            "request_id": "req-pay-2",
            "message": "retrying request",
        },
    ]

    with tempfile.TemporaryDirectory(
        prefix="logloom-ci-recovery-", dir=os.environ.get("TMPDIR") or None
    ) as temporary_dir:
        directory = Path(temporary_dir)
        input_path = directory / "service.jsonl"
        output_path = directory / "payments.jsonl"
        input_lines = [json.dumps(row, ensure_ascii=False) for row in expected_rows]
        original = "\n".join(input_lines) + "\n"
        input_path.write_text(original, encoding="utf-8")
        original_bytes = input_path.read_bytes()

        result = subprocess.run(
            [
                str(binary),
                "export",
                str(input_path),
                "--format",
                "jsonl",
                "--output",
                str(output_path),
                "--field",
                "service",
                "--value",
                "payments",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        output = result.stdout + result.stderr
        if result.returncode != 0:
            raise SystemExit(f"真实 CLI 导入、字段筛选与导出失败：\n{output}")

        exported_rows = [
            json.loads(line)
            for line in output_path.read_text(encoding="utf-8").splitlines()
        ]
        expected_lines = [1, 3]
        if len(exported_rows) != 2:
            raise SystemExit(f"字段筛选应导出 2 条记录，实际为 {len(exported_rows)} 条。")
        if [row["line_number"] for row in exported_rows] != expected_lines:
            raise SystemExit("导出结果的原始行号不正确；应只命中第 1、3 行。")
        if [row["fields"]["service"] for row in exported_rows] != [
            "payments-api",
            "payments-worker",
        ]:
            raise SystemExit("导出结果未按 service 字段和值正确筛选。")
        if [row["raw"] for row in exported_rows] != [
            input_lines[index] for index in (0, 2)
        ]:
            raise SystemExit("JSONL 导出未保留匹配记录的原始日志内容。")
        if "命中 2 条" not in output:
            raise SystemExit(f"CLI 命中数量提示不正确：\n{output}")
        if input_path.read_bytes() != original_bytes:
            raise SystemExit("筛选导出意外修改了原始日志文件。")

        print("恢复冒烟验证通过：真实 CLI 已导入临时日志，按 service 字段筛选并导出 2 条匹配记录；原始日志未被修改。")


if __name__ == "__main__":
    main()
