#!/usr/bin/env python3
"""用真实 CLI 验证错误窗口计数、频率、分组和 Markdown 导出。"""

from __future__ import annotations

import argparse
import json
import math
import os
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
WINDOW_OPTIONS = (
    "--before-from", "2026-12-20T09:00:00Z",
    "--before-to", "2026-12-20T09:10:00Z",
    "--after-from", "2026-12-20T10:00:00Z",
    "--after-to", "2026-12-20T10:05:00Z",
)
COUNTS = {"added": 1, "removed": 1, "increased": 4, "decreased": 1, "unchanged": 1}
EXPECTED_ROWS = {
    "RETRY": ("increased", 4, 3, 0.4, 0.6, 50.0, (2, 3, 4, 5), (7, 8, 9), "api.jsonl"),
    "REMOVED": ("removed", 1, 0, 0.1, 0.0, -100.0, (6,), (), "api.jsonl"),
    "ADDED": ("added", 0, 1, 0.0, 0.2, None, (), (10,), "api.jsonl"),
    "DATABASE": ("increased", 1, 2, 0.1, 0.4, 300.0, (1,), (4, 5), "worker.jsonl"),
    "PAY-17": ("increased", 1, 1, 0.1, 0.2, 100.0, (2,), (6,), "worker.jsonl"),
    "PAY-18": ("increased", 1, 1, 0.1, 0.2, 100.0, (3,), (7,), "worker.jsonl"),
    "RECOVERED": (
        "decreased", 3, 1, 0.3, 0.2, -100.0 / 3.0, (9, 10, 11), (12,), "worker.jsonl",
    ),
    "STEADY": ("unchanged", 2, 1, 0.2, 0.2, 0.0, (13, 14), (15,), "worker.jsonl"),
}


def expect(actual: Any, expected: Any, description: str) -> None:
    if actual != expected:
        raise AssertionError(f"{description}：预期 {expected!r}，实际 {actual!r}")


def expect_rate(actual: Any, expected: float, description: str) -> None:
    if isinstance(actual, bool) or not isinstance(actual, (int, float)):
        raise AssertionError(f"{description}：应为数值，实际 {actual!r}")
    if not math.isclose(actual, expected, rel_tol=1e-9, abs_tol=1e-9):
        raise AssertionError(f"{description}：预期 {expected!r}，实际 {actual!r}")


def resolve_binary() -> Path:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", "--binary", type=Path, help="已构建的 logloom 二进制路径")
    arguments = parser.parse_args()
    target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    if not target.is_absolute():
        target = ROOT / target
    candidates = [arguments.bin] if arguments.bin else [
        target / "debug" / "logloom",
        target / "release" / "logloom",
    ]
    for candidate in candidates:
        binary = candidate.expanduser().resolve()
        if binary.is_file() and os.access(binary, os.X_OK):
            return binary
    searched = "、".join(str(candidate) for candidate in candidates)
    raise AssertionError(f"找不到可执行的 logloom（已检查 {searched}）；请先构建或使用 --bin")


def record(timestamp: str | None, level: str, code: str, message: str) -> str:
    payload = {
        "level": level,
        "error_code": code,
        "event_name": code.lower(),
        "message": message,
    }
    if timestamp is not None:
        payload["timestamp"] = timestamp
    return json.dumps(payload, ensure_ascii=False, separators=(",", ":"))


def create_fixtures(directory: Path) -> dict[Path, bytes]:
    api_lines = [
        record("2026-12-20T08:59:59Z", "ERROR", "OUTSIDE", "窗口之前的错误"),
        record("2026-12-20T09:00:00Z", "ERROR", "RETRY", "上游容量不足"),
        record("2026-12-20T09:02:00Z", "ERROR", "RETRY", "上游容量不足"),
        record("2026-12-20T09:04:00Z", "ERROR", "RETRY", "上游容量不足"),
        record("2026-12-20T09:10:00Z", "ERROR", "RETRY", "上游容量不足"),
        record("2026-12-20T09:03:00Z", "ERROR", "REMOVED", "旧接口不可用"),
        record("2026-12-20T10:00:00Z", "ERROR", "RETRY", "上游容量不足"),
        record("2026-12-20T10:02:00Z", "ERROR", "RETRY", "上游容量不足"),
        record("2026-12-20T10:05:00Z", "ERROR", "RETRY", "上游容量不足"),
        record("2026-12-20T10:03:00Z", "ERROR", "ADDED", "新缓存不可用"),
        record("2026-12-20T10:05:01Z", "ERROR", "OUTSIDE", "窗口之后的错误"),
        record("not-a-time", "ERROR", "BAD-TIME", "无效时间戳错误"),
        record(None, "ERROR", "MISSING-TIME", "缺少时间戳错误"),
        record("2026-12-20T09:05:00Z", "INFO", "RETRY", "ERROR 已恢复"),
    ]
    worker_lines = [
        record("2026-12-20T09:01:00Z", "ERROR", "DATABASE", "数据库连接失败"),
        record("2026-12-20T09:06:00Z", "ERROR", "PAY-17", "支付被拒绝"),
        record("2026-12-20T09:07:00Z", "ERROR", "PAY-18", "支付被拒绝"),
        record("2026-12-20T10:01:00Z", "ERROR", "DATABASE", "数据库连接失败"),
        record("2026-12-20T10:02:00Z", "ERROR", "DATABASE", "数据库连接失败"),
        record("2026-12-20T10:03:00Z", "ERROR", "PAY-17", "支付被拒绝"),
        record("2026-12-20T10:04:00Z", "ERROR", "PAY-18", "支付被拒绝"),
        record("2026-12-20T10:02:00Z", "WARN", "DATABASE", "ERROR 重试即将开始"),
        record("2026-12-20T09:00:00Z", "ERROR", "RECOVERED", "队列处理延迟"),
        record("2026-12-20T09:02:00Z", "ERROR", "RECOVERED", "队列处理延迟"),
        record("2026-12-20T09:04:00Z", "ERROR", "RECOVERED", "队列处理延迟"),
        record("2026-12-20T10:01:00Z", "ERROR", "RECOVERED", "队列处理延迟"),
        record("2026-12-20T09:01:00Z", "ERROR", "STEADY", "后台任务异常"),
        record("2026-12-20T09:03:00Z", "ERROR", "STEADY", "后台任务异常"),
        record("2026-12-20T10:02:00Z", "ERROR", "STEADY", "后台任务异常"),
    ]
    inputs = {
        directory / "api.jsonl": ("\n".join(api_lines) + "\n").encode("utf-8"),
        directory / "worker.jsonl": ("\n".join(worker_lines) + "\n").encode("utf-8"),
    }
    for path, content in inputs.items():
        path.write_bytes(content)
    return inputs


def run_compare(
    binary: Path, inputs: dict[Path, bytes], *options: str,
    window_options: tuple[str, ...] = WINDOW_OPTIONS,
) -> subprocess.CompletedProcess[str]:
    command = [
        str(binary), "error-window-compare", *(str(path) for path in inputs),
        *window_options, *options,
    ]
    print(f"\n实际命令：{shlex.join(command)}", flush=True)
    try:
        result = subprocess.run(
            command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8",
            timeout=30, check=False,
        )
        print(f"退出码：{result.returncode}")
        for label, output in (("标准输出", result.stdout), ("标准错误", result.stderr)):
            print(f"{label}：")
            print(output, end="" if output.endswith("\n") else "\n", flush=True)
        expect(result.returncode, 0, "正式 CLI 退出状态")
        return result
    finally:
        for path, content in inputs.items():
            expect(path.read_bytes(), content, f"输入文件必须逐字节保持不变：{path}")


def verify_entries(
    entries: list[dict[str, Any]], source: Path, lines: tuple[int, ...],
    inputs: dict[Path, bytes],
) -> None:
    expect(len(entries), len(lines), f"{source.name} 原始记录数量")
    original_lines = inputs[source].decode("utf-8").splitlines()
    for entry, line_number in zip(entries, lines):
        original = original_lines[line_number - 1]
        payload = json.loads(original)
        expect(entry["source"], str(source), "原始来源路径")
        expect(entry["line_number"], line_number, "原始行号")
        expect(entry["raw"], original, "原始日志文本")
        expect(entry["level"], "ERROR", "错误级别")
        expect(entry["message"], payload["message"], "原始消息")
        expect(entry["fields"]["error_code"], payload["error_code"], "完整错误码")


def verify_json(report: dict[str, Any], inputs: dict[Path, bytes]) -> None:
    directory = next(iter(inputs)).parent
    expect(report["source"], None, "不应隐式筛选日志来源")
    expect(report["key_field"], "error_code", "自定义分组字段")
    expect(report["left_window"], {"from": WINDOW_OPTIONS[1], "to": WINDOW_OPTIONS[3]}, "之前窗口")
    expect(report["right_window"], {"from": WINDOW_OPTIONS[5], "to": WINDOW_OPTIONS[7]}, "之后窗口")
    expect_rate(report["left_duration_seconds"], 600.0, "之前窗口秒数")
    expect_rate(report["right_duration_seconds"], 300.0, "之后窗口秒数")
    expect(report["left_total_errors"], 13, "之前错误总数（含窗口边界）")
    expect(report["right_total_errors"], 10, "之后错误总数（含窗口边界）")
    expect_rate(report["left_rate_per_minute"], 1.3, "之前全部错误每分钟频率")
    expect_rate(report["right_rate_per_minute"], 2.0, "之后全部错误每分钟频率")
    expect(report["counts"], COUNTS, "按频率分类的组数")
    expect(report["untimed_error_count"], 2, "无法归入窗口的错误数")
    verify_entries(report["untimed_errors"], directory / "api.jsonl", (12, 13), inputs)
    rows = {row["key_value"]: row for row in report["rows"]}
    expect(len(report["rows"]), len(EXPECTED_ROWS), "分组数（不得合并 PAY-17 与 PAY-18）")
    expect(set(rows), set(EXPECTED_ROWS), "精确的错误码集合（排除窗口外及非错误记录）")
    for code, expected in EXPECTED_ROWS.items():
        kind, left, right, left_rate, right_rate, percent, left_lines, right_lines, filename = expected
        row = rows[code]
        expect(row["kind"], kind, f"{code} 频率变化类别")
        expect(row["level"], "ERROR", f"{code} 错误级别")
        expect(row["normalized_key"], f"error_code={code}", f"{code} 完整分组键")
        expect(row["left_count"], left, f"{code} 之前次数")
        expect(row["right_count"], right, f"{code} 之后次数")
        expect(row["delta"], right - left, f"{code} 原始次数差")
        expect_rate(row["left_rate_per_minute"], left_rate, f"{code} 之前每分钟频率")
        expect_rate(row["right_rate_per_minute"], right_rate, f"{code} 之后每分钟频率")
        expect_rate(row["rate_delta_per_minute"], right_rate - left_rate, f"{code} 每分钟频率差")
        if percent is None:
            expect(row["rate_change_percent"], None, f"{code} 零基线不应输出无限百分比")
        else:
            expect_rate(row["rate_change_percent"], percent, f"{code} 频率变化百分比")
        for side, expected_count, expected_lines in (
            ("left", left, left_lines), ("right", right, right_lines),
        ):
            group = row[side]
            if expected_count == 0:
                expect(group, None, f"{code} {side} 不应包含不存在的错误组")
                continue
            expect(group["count"], expected_count, f"{code} {side} 组内次数")
            verify_entries(group["entries"], directory / filename, expected_lines, inputs)


def verify_message_grouping(report: dict[str, Any]) -> None:
    expect(report["key_field"], None, "默认按完整消息分组")
    expect(len(report["rows"]), 7, "同文错误码按消息合并后的组数")
    payment_rows = [row for row in report["rows"] if row["normalized_key"] == "支付被拒绝"]
    expect(len(payment_rows), 1, "完全同文的消息应归为同一组")
    payment = payment_rows[0]
    expect(payment["key_value"], None, "默认分组不应带自定义字段值")
    expect(payment["left_count"], 2, "同文消息之前总数")
    expect(payment["right_count"], 2, "同文消息之后总数")
    expect_rate(payment["left_rate_per_minute"], 0.2, "同文消息之前频率")
    expect_rate(payment["right_rate_per_minute"], 0.4, "同文消息之后频率")


def verify_official_example(binary: Path) -> None:
    example = ROOT / "examples" / "error_window_comparison" / "events.jsonl"
    inputs = {example: example.read_bytes()}
    window_options = (
        "--before-from", "2026-12-20T09:00:00Z",
        "--before-to", "2026-12-20T12:00:00Z",
        "--after-from", "2026-12-20T14:00:00Z",
        "--after-to", "2026-12-20T15:00:00Z",
    )
    result = run_compare(
        binary, inputs, "--group-by", "error_code", "--json",
        window_options=window_options,
    )
    report = json.loads(result.stdout)
    expect(report["left_total_errors"], 8, "官方样例之前错误总数")
    expect(report["right_total_errors"], 8, "官方样例之后错误总数")
    expect(report["counts"], {
        "added": 1, "removed": 1, "increased": 4, "decreased": 0, "unchanged": 0,
    }, "官方 180/60 分钟样例按频率分类的组数")
    rows = {row["key_value"]: row for row in report["rows"]}
    expect(set(rows), {
        "CACHE-SHARD", "LEGACY-RETIRE", "DB-POOL", "RATE-LIMIT", "PAY-17", "PAY-18",
    }, "官方样例错误码集合")
    for code in ("RATE-LIMIT", "PAY-17", "PAY-18"):
        row = rows[code]
        expect(row["kind"], "increased", f"官方样例 {code} 频率分类")
        expect_rate(row["rate_change_percent"], 50.0 if code == "RATE-LIMIT" else 200.0,
                    f"官方样例 {code} 频率变化")
    expect((rows["RATE-LIMIT"]["left_count"], rows["RATE-LIMIT"]["right_count"]), (4, 2),
           "官方样例 RATE-LIMIT 原始次数")
    print("官方 180/60 分钟样例频率分类验证通过。", flush=True)


def markdown_escape(value: str) -> str:
    return (
        value.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
        .replace("\\", "\\\\").replace("|", "\\|").replace("\n", "<br>").replace("\r", "")
        .replace("`", "\\`").replace("[", "\\[").replace("]", "\\]")
        .replace("*", "\\*").replace("_", "\\_")
    )


def verify_rendered(output: str, inputs: dict[Path, bytes], *, markdown: bool = False) -> None:
    fragments = [
        "错误窗口对比", "每分钟", "1.300000", "2.000000",
        "新增 1，消失 1，增加 4，减少 1，未变化 1",
        "缺少或无法解析时间戳的错误：2 条" if markdown else "缺少或无法解析时间戳的错误 2 条",
        "+50.00%",
    ]
    fragments.extend(f"error_code={code}" for code in EXPECTED_ROWS)
    if markdown:
        fragments.append("# ")
    for fragment in fragments:
        fragment = markdown_escape(fragment) if markdown else fragment
        if fragment not in output:
            raise AssertionError(f"{'Markdown' if markdown else '文本'}输出缺少 {fragment!r}")
    directory = next(iter(inputs)).parent
    for filename, line_number in (("api.jsonl", 10), ("api.jsonl", 12), ("api.jsonl", 13), ("worker.jsonl", 5)):
        source = directory / filename
        original = inputs[source].decode("utf-8").splitlines()[line_number - 1]
        for fragment in (f"{source}:{line_number}", original):
            fragment = markdown_escape(fragment) if markdown else fragment
            if fragment not in output:
                raise AssertionError(f"输出未保留原始位置或日志文本：{fragment}")


def smoke(binary: Path) -> None:
    verify_official_example(binary)
    with tempfile.TemporaryDirectory(prefix="logloom-error-window-") as temporary:
        directory = Path(temporary)
        inputs = create_fixtures(directory)
        structured = run_compare(binary, inputs, "--group-by", "error_code", "--json")
        verify_json(json.loads(structured.stdout), inputs)
        message_grouped = run_compare(binary, inputs, "--json")
        verify_message_grouping(json.loads(message_grouped.stdout))
        rendered = run_compare(binary, inputs, "--group-by", "error_code")
        verify_rendered(rendered.stdout, inputs)
        destination = directory / "comparison.md"
        run_compare(binary, inputs, "--group-by", "error_code", "--markdown", str(destination))
        if not destination.is_file():
            raise AssertionError(f"--markdown 未创建报告：{destination}")
        markdown = destination.read_text(encoding="utf-8")
        print(f"\n实际 Markdown 文件：{destination}\n{markdown}", flush=True)
        verify_rendered(markdown, inputs, markdown=True)
    print("错误窗口比较端到端冒烟验证通过：计数、频率、精确分组、原始位置、无时间戳错误及 Markdown。")


def main() -> int:
    try:
        smoke(resolve_binary())
        return 0
    except (AssertionError, KeyError, TypeError, ValueError, OSError, subprocess.SubprocessError) as error:
        print(f"错误窗口比较冒烟验证失败：{error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
