#!/usr/bin/env python3
"""用真实 release CLI 验证 incident-brief Markdown 摘要。"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
QUERY = "INCIDENT-BRIEF-SMOKE"
TIMESTAMPS = (
    "2026-12-18T10:00:01Z",
    "2026-12-18T10:00:02Z",
    "2026-12-18T10:00:03Z",
    "2026-12-18T10:00:04Z",
)
MESSAGES = (
    "INCIDENT-BRIEF-SMOKE api database pool exhausted",
    "INCIDENT-BRIEF-SMOKE worker ready",
    "INCIDENT-BRIEF-SMOKE api recovered",
    "INCIDENT-BRIEF-SMOKE upstream connection refused",
)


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


def resolve_binary(args: argparse.Namespace, temporary_dir: Path) -> Path:
    if args.binary is not None and args.binary_option is not None:
        raise SystemExit("指定 logloom 二进制时，请在位置参数与 --binary 之间二选一。")

    configured = args.binary_option or args.binary
    if configured is not None:
        binary = configured.resolve()
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise RuntimeError(f"logloom 二进制不存在或不可执行：{binary}")
        return binary

    binary_name = "logloom.exe" if os.name == "nt" else "logloom"
    target_dir = temporary_dir / "cargo-target"
    environment = os.environ.copy()
    environment["CARGO_TARGET_DIR"] = str(target_dir)
    try:
        result = subprocess.run(
            ["cargo", "build", "--release", "--bin", "logloom"],
            cwd=ROOT,
            env=environment,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise RuntimeError(f"无法运行 cargo build --release：{error}") from error
    if result.returncode != 0:
        raise RuntimeError(
            f"cargo build --release 失败（退出码 {result.returncode}）：\n"
            f"标准输出：\n{result.stdout}\n标准错误：\n{result.stderr}"
        )

    binary = target_dir / "release" / binary_name
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise RuntimeError(f"release 构建成功，但找不到可执行文件：{binary}")
    return binary.resolve()


def write_logs(directory: Path) -> None:
    api_records = [
        {"timestamp": TIMESTAMPS[2], "level": "ERROR", "message": MESSAGES[0]},
        {"timestamp": TIMESTAMPS[0], "level": "INFO", "message": MESSAGES[2]},
        {"timestamp": TIMESTAMPS[3], "level": "ERROR", "message": MESSAGES[3]},
    ]
    worker_records = [
        {"timestamp": TIMESTAMPS[1], "level": "INFO", "message": MESSAGES[1]},
    ]
    for filename, records in (("api.jsonl", api_records), ("worker.jsonl", worker_records)):
        contents = "\n".join(
            json.dumps(record, ensure_ascii=False, separators=(",", ":"))
            for record in records
        )
        (directory / filename).write_text(contents + "\n", encoding="utf-8")


def run_brief(binary: Path, directory: Path, output_name: str, query: str) -> subprocess.CompletedProcess[str]:
    command = [
        str(binary),
        "incident-brief",
        "api.jsonl",
        "worker.jsonl",
        "--query",
        query,
        "--output",
        output_name,
    ]
    try:
        result = subprocess.run(
            command,
            cwd=directory,
            capture_output=True,
            text=True,
            check=False,
        )
    except OSError as error:
        raise RuntimeError(f"无法运行 incident-brief：{error}") from error
    if result.returncode != 0:
        raise RuntimeError(
            f"incident-brief 查询失败（退出码 {result.returncode}）：\n"
            f"命令：{' '.join(command)}\n"
            f"标准输出：\n{result.stdout}\n标准错误：\n{result.stderr}"
        )
    return result


def read_report(path: Path, description: str) -> str:
    if not path.is_file():
        raise AssertionError(f"{description}没有生成 Markdown 文件：{path}")
    try:
        report = path.read_text(encoding="utf-8")
    except OSError as error:
        raise AssertionError(f"无法读取{description}：{error}") from error
    if not report.strip():
        raise AssertionError(f"{description}内容为空：{path}")
    return report


def require_count(report: str) -> None:
    if not re.search(r"(?m)^.*(?:匹配数\s*[：:]\s*4|4\s*条|共\s*4|总计\s*4).*$", report):
        raise AssertionError(f"摘要未明确报告 4 条匹配日志：\n{report}")


def require_level_count(report: str, level: str) -> None:
    for line in report.splitlines():
        if level in line.upper() and re.search(r"(?<!\d)2(?!\d)", line):
            return
    raise AssertionError(f"摘要未明确报告 {level}=2：\n{report}")


def check_report(report: str) -> None:
    require_count(report)
    require_level_count(report, "INFO")
    require_level_count(report, "ERROR")

    time_range_lines = [
        line for line in report.splitlines() if "时间范围" in line or "时间跨度" in line
    ]
    if not time_range_lines or not any(
        "10:00:01" in line and "10:00:04" in line for line in time_range_lines
    ):
        raise AssertionError(f"摘要未在时间范围字段中报告 10:00:01 至 10:00:04：\n{report}")

    for expected in (
        "INCIDENT-BRIEF-SMOKE api database pool exhausted",
        "INCIDENT-BRIEF-SMOKE upstream connection refused",
    ):
        if expected not in report:
            raise AssertionError(f"摘要缺少错误内容 {expected!r}：\n{report}")

    locations = ("api.jsonl:2", "worker.jsonl:1", "api.jsonl:1", "api.jsonl:3")
    positions = [report.find(location) for location in locations]
    if any(position < 0 for position in positions):
        raise AssertionError(f"摘要缺少来源路径或原始行号：{locations!r}\n{report}")
    if positions != sorted(positions):
        raise AssertionError(
            "摘要日志未按时间升序展示来源路径和原始行号："
            f"{list(zip(locations, positions, strict=True))!r}\n{report}"
        )


def check_empty_result(result: subprocess.CompletedProcess[str], report: str) -> None:
    explicit_prompts = (
        "没有匹配到任何日志记录",
        "没有找到符合条件的日志",
        "没有匹配的日志",
        "未找到符合条件的日志",
        "没有符合条件的日志",
        "暂无符合条件的日志",
        "没有匹配的记录",
        "未找到匹配的日志",
    )
    combined = f"{report}\n{result.stdout}\n{result.stderr}"
    if not any(prompt in combined for prompt in explicit_prompts):
        raise AssertionError(f"空结果摘要缺少明确中文提示：\n{combined}")


def main() -> int:
    args = parse_args()
    with tempfile.TemporaryDirectory(prefix="logloom-incident-brief-") as temporary:
        directory = Path(temporary)
        binary = resolve_binary(args, directory)
        write_logs(directory)

        result = run_brief(binary, directory, "incident-brief.md", QUERY)
        report = read_report(directory / "incident-brief.md", "事故简报")
        check_report(report)

        empty_result = run_brief(
            binary,
            directory,
            "incident-brief-empty.md",
            "INCIDENT-BRIEF-SMOKE-NO-MATCH",
        )
        empty_report = read_report(directory / "incident-brief-empty.md", "空结果事故简报")
        check_empty_result(empty_result, empty_report)

    print("incident-brief 冒烟验证通过：数量、时间范围、级别统计、错误内容、位置、时间顺序及空结果提示均符合预期。")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (AssertionError, OSError, RuntimeError) as error:
        raise SystemExit(f"incident-brief 冒烟验证失败：{error}") from error
