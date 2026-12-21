#!/usr/bin/env python3
"""用真实二进制验证发布前后错误日志对比及输入文件保护。"""

from __future__ import annotations

import argparse
import json
import os
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[1]
COUNTS = {"added": 2, "removed": 2, "increased": 1, "decreased": 1, "unchanged": 5}
ROWS = {
    ("ERROR", "databaseerror: connection failed at <timestamp> request_id=<request_id>"): (
        "increased", (2, 3), (2, 3, 4)
    ),
    ("ERROR", "timeouterror: upstream timeout trace_id=<request_id>"): (
        "decreased", (4, 5, 6), (5,)
    ),
    ("ERROR", "legacyerror: removed endpoint unavailable"): ("removed", (7,), ()),
    ("ERROR", "configerror: new endpoint unavailable request_id=<request_id>"): (
        "added", (), (6, 7)
    ),
    ("ERROR", "sharederror: storage unavailable request_id=<request_id>"): (
        "unchanged", (8,), (8,)
    ),
    ("FATAL", "sharederror: storage unavailable request_id=<request_id>"): (
        "unchanged", (9,), (9,)
    ),
    ("CRITICAL", "sharederror: storage unavailable request_id=<request_id>"): (
        "unchanged", (10,), (10,)
    ),
    ("ERROR", "httperror: status=503 request_id=<request_id>"): ("removed", (11,), ()),
    ("ERROR", "httperror: status=504 request_id=<request_id>"): ("added", (), (11,)),
    ("ERROR", "networkerror: 中文连接失败 request_id=<request_id>"): (
        "unchanged", (12,), (12,)
    ),
    ("ERROR", "storageerror: 中文连接失败 request_id=<request_id>"): (
        "unchanged", (13,), (13,)
    ),
}


def expect(actual: Any, expected: Any, description: str) -> None:
    if actual != expected:
        raise AssertionError(f"{description}：预期 {expected!r}，实际 {actual!r}")


def resolve_binary() -> Path:
    parser = argparse.ArgumentParser(description=__doc__, add_help=False)
    parser.add_argument("-h", "--help", action="help", help="显示帮助并退出")
    parser.add_argument("--bin", type=Path, help="已构建的 logloom 二进制路径")
    arguments = parser.parse_args()
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    binary = (arguments.bin or target / "debug" / "logloom").resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise AssertionError(f"找不到可执行文件 {binary}；请先构建，或用 --bin 指定路径")
    return binary


def log_lines(hour: int, side: str) -> list[str]:
    def record(minute: int, level: str, message: str, error_type: str = "") -> str:
        payload: dict[str, Any] = {
            "timestamp": f"2026-12-18T{hour:02d}:{minute:02d}:00Z",
            "level": level,
            "message": message,
        }
        if error_type:
            payload["exception"] = {"type": error_type}
        return json.dumps(payload, ensure_ascii=False)

    database = [
        record(
            minute,
            "ERROR",
            f"DatabaseError: connection failed at 2026-12-18T{hour:02d}:{minute:02d}:00Z "
            f"request_id={side}-database-{minute}",
        )
        for minute in (1, 2, 3)
    ]
    timeout = [
        record(minute, "ERROR", f"TimeoutError: upstream timeout trace_id={side}-{minute}")
        for minute in (3, 4, 5)
    ]
    changed = (
        database[:2] + timeout + [record(6, "ERROR", "LegacyError: removed endpoint unavailable")]
        if side == "before"
        else database
        + timeout[:1]
        + [
            record(minute, "ERROR", f"ConfigError: new endpoint unavailable request_id={side}-{minute}")
            for minute in (5, 6)
        ]
    )
    return (
        [record(0, "INFO", "service started; previous ERROR cleared")]
        + changed
        + [
            record(7, level, f"SharedError: storage unavailable request_id={side}-{level}")
            for level in ("ERROR", "FATAL", "CRITICAL")
        ]
        + [
            record(8, "ERROR", f"HttpError: status={503 if side == 'before' else 504} request_id={side}"),
            record(9, "ERROR", f"中文连接失败 request_id={side}", "NetworkError"),
            record(10, "ERROR", f"中文连接失败 request_id={side}", "StorageError"),
            record(11, "WARN", "ERROR count is healthy"),
            f"2026-12-18T{hour:02d}:20:00Z NOTICE health probe undecided",
        ]
    )


def verify_inputs(inputs: dict[Path, bytes]) -> None:
    for path, original in inputs.items():
        expect(path.read_bytes(), original, f"输入文件必须逐字节保持不变：{path}")


def run_compare(
    binary: Path,
    inputs: dict[Path, bytes],
    before: Path,
    after: Path,
    *options: str,
    success: bool = True,
) -> subprocess.CompletedProcess[str]:
    command = [str(binary), "error-log-compare", str(before), str(after), *options]
    print(f"\n实际命令：{shlex.join(command)}", flush=True)
    try:
        result = subprocess.run(
            command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8", timeout=30,
            check=False,
        )
        print(f"退出码：{result.returncode}")
        for label, output in (("标准输出", result.stdout), ("标准错误", result.stderr)):
            print(f"{label}：")
            print(output, end="" if output.endswith("\n") else "\n", flush=True)
        expect(result.returncode == 0, success, "命令退出状态")
        return result
    finally:
        verify_inputs(inputs)


def verify_report(
    payload: dict[str, Any], inputs: dict[Path, bytes], before: Path, after: Path,
    rows: dict = ROWS, counts: dict = COUNTS,
) -> None:
    expect(payload["counts"], counts, "错误组变化汇总")
    actual_rows = {(row["level"], row["normalized_key"]): row for row in payload["rows"]}
    expect(len(actual_rows), len(payload["rows"]), "错误指纹不得重复")
    expect(set(actual_rows), set(rows), "同正文跨时间合并、不同正文和级别及异常类型分离")
    for side, path in (("before", before), ("after", after)):
        hour = "09" if path == before else "10"
        expect(payload[side], {
            "source": str(path), "record_count": 15, "error_record_count": 12,
            "unrecognized_records": 1,
            "timestamp_range": {
                "earliest": f"2026-12-18T{hour}:00:00Z",
                "latest": f"2026-12-18T{hour}:20:00Z",
            },
        }, f"{side} 的来源、时间范围和记录统计")
    for fingerprint, (kind, before_lines, after_lines) in rows.items():
        row = actual_rows[fingerprint]
        expect(row["kind"], kind, f"{fingerprint} 的变化类型")
        expect((row["before_count"], row["after_count"], row["delta"]), (
            len(before_lines), len(after_lines), len(after_lines) - len(before_lines),
        ), f"{fingerprint} 的两侧计数及差值")
        for side, path, line_numbers in (
            ("before", before, before_lines), ("after", after, after_lines)
        ):
            group = row[side]
            if not line_numbers:
                expect(group, None, f"{fingerprint} 的缺失侧 {side}")
                continue
            expect(group["count"], len(line_numbers), f"{fingerprint} 的 {side} 分组计数")
            expect((group["level"], group["normalized_message"]), fingerprint, "分组身份")
            original_lines = inputs[path].decode("utf-8").splitlines()
            expect([
                (entry["source"], entry["line_number"], entry["raw"], entry["level"])
                for entry in group["entries"]
            ], [
                (str(path), line_number, original_lines[line_number - 1], fingerprint[0])
                for line_number in line_numbers
            ], f"{fingerprint} 的 {side} 全部原始行及路径、行号")
            expect((group["first_source"], group["first_line_number"],
                    group["last_source"], group["last_line_number"]),
                   (str(path), line_numbers[0], str(path), line_numbers[-1]), "分组首末位置")


def smoke(binary: Path, directory: Path) -> None:
    before = directory / "发布前 日志.jsonl"
    after = directory / "发布后 日志.jsonl"
    quiet = directory / "只有普通级别.jsonl"
    empty = directory / "空日志.jsonl"
    unrecognized = directory / "无法识别级别.jsonl"
    inputs = {
        before: ("\r\n".join(log_lines(9, "before")) + "\r\n").encode("utf-8"),
        after: "\n".join(log_lines(10, "after")).encode("utf-8"),
        quiet: b'{"level":"INFO","message":"ERROR is only message text"}\n'
               b'{"level":"WARN","message":"FATAL is only message text"}\n',
        empty: b"",
        unrecognized: b'{"level":"NOTICE","message":"health probe"}\n',
    }
    for path, content in inputs.items():
        path.write_bytes(content)
    try:
        text = run_compare(binary, inputs, before, after).stdout
        expect("错误组变化：新增 2，消失 2，次数增加 1，次数减少 1，未变化 5" in text,
               True, "默认文本摘要")
        labels = {"added": "新增", "removed": "消失", "increased": "次数增加",
                  "decreased": "次数减少", "unchanged": "未变化"}
        for (level, key), (kind, before_lines, after_lines) in ROWS.items():
            expect(f"[{labels[kind]}] [{level}] {key}" in text, True, "默认文本错误组")
            for path, line_numbers in ((before, before_lines), (after, after_lines)):
                original_lines = inputs[path].decode("utf-8").splitlines()
                for line_number in line_numbers:
                    expect(f"{path}:{line_number} | {original_lines[line_number - 1]}" in text,
                           True, "默认文本原始行定位")
        expect("previous ERROR cleared" in text or "ERROR count is healthy" in text,
               False, "INFO 和 WARN 不得纳入错误分组")
        result = run_compare(binary, inputs, before, after, "--json")
        report = json.loads(result.stdout)
        verify_report(report, inputs, before, after)
        repeated = run_compare(binary, inputs, before, after, "--json")
        expect(repeated.stdout, result.stdout, "重复执行的完整 JSON 必须稳定")
        expect(run_compare(binary, inputs, before, after).stdout, text, "重复文本必须稳定")
        output = directory / "对比 报告.json"
        run_compare(binary, inputs, before, after, "--output", str(output))
        expect(json.loads(output.read_text(encoding="utf-8")), report, "文件报告与标准输出 JSON 一致")

        same = run_compare(binary, inputs, before, before).stdout
        expect("无差异" in same, True, "相同输入必须有明确无差异提示")
        same_rows = {key: ("unchanged", locations, locations)
                     for key, (_, locations, _) in ROWS.items() if locations}
        same_counts = dict.fromkeys(COUNTS, 0)
        same_counts["unchanged"] = 9
        verify_report(json.loads(run_compare(binary, inputs, before, before, "--json").stdout),
                      inputs, before, before, same_rows, same_counts)

        quiet_text = run_compare(binary, inputs, quiet, empty).stdout
        expect(any(message in quiet_text for message in (
            "无错误", "没有错误", "未发现错误", "没有可比较的错误", "未发现可比较的错误"
        )), True, "无错误日志必须有明确空结果提示")
        expect(f"发布前日志（{quiet}）已读取 2 条记录" in quiet_text,
               True, "普通级别输入必须单独报告发布前侧")
        expect(f"发布后日志（{empty}）为空，无法从该侧确认错误模式" in quiet_text,
               True, "空输入必须单独报告发布后侧")
        expect("新增 0，消失 0" in quiet_text, True, "空输入不得误报新增或消失错误模式")
        quiet_report = json.loads(run_compare(binary, inputs, quiet, empty, "--json").stdout)
        expect(quiet_report["rows"], [], "普通级别日志与空文件的错误列表必须为空")
        expect(quiet_report["counts"], dict.fromkeys(COUNTS, 0), "空结果变化汇总")
        for side, path, count in (("before", quiet, 2), ("after", empty, 0)):
            expect(quiet_report[side], {
                "source": str(path), "record_count": count, "error_record_count": 0,
                "unrecognized_records": 0, "timestamp_range": {"earliest": None, "latest": None},
            }, "无错误日志与空文件的统计")
        unrecognized_text = run_compare(binary, inputs, unrecognized, after).stdout
        expect(f"发布前日志（{unrecognized}）有 1 条记录，但均无法识别日志级别" in unrecognized_text,
               True, "无法识别级别的发布前日志必须有单侧提示")
        expect("[新增] [ERROR] configerror: new endpoint unavailable" in unrecognized_text,
               True, "新增错误仍应明确标为新增")
        missing = directory / "不存在.jsonl"
        for left, right in ((missing, after), (before, missing)):
            failure = run_compare(binary, inputs, left, right, "--json", success=False)
            expect(str(missing) in failure.stderr, True, "缺失输入诊断必须包含路径")
        missing_before = directory / "缺失发布前.log"
        missing_after = directory / "缺失发布后.log"
        failure = run_compare(binary, inputs, missing_before, missing_after, success=False)
        expect(f"读取发布前日志文件 {missing_before} 失败" in failure.stderr,
               True, "发布前读取错误必须单独指出")
        expect(f"读取发布后日志文件 {missing_after} 失败" in failure.stderr,
               True, "发布后读取错误必须单独指出")

        for label, source in (("发布前", before), ("发布后", after)):
            symlink = directory / f"{label}软链接.jsonl"
            hardlink = directory / f"{label}硬链接.jsonl"
            symlink.symlink_to(source)
            os.link(source, hardlink)
            for destination in (source, symlink, hardlink):
                failure = run_compare(binary, inputs, before, after,
                                      "--output", str(destination), success=False)
                expect("覆盖" in failure.stderr, True, "覆盖源日志必须有明确拒绝提示")
                expect(destination.read_bytes(), inputs[source], "输出别名不得改写日志内容")
    finally:
        verify_inputs(inputs)


def main() -> int:
    try:
        binary = resolve_binary()
        with tempfile.TemporaryDirectory(prefix="logloom-error-diff-") as temporary:
            smoke(binary, Path(temporary))
        print("\n发布错误差异冒烟验证通过；所有输入文件逐字节保持不变。")
        return 0
    except (AssertionError, KeyError, OSError, ValueError, subprocess.SubprocessError) as error:
        print(f"\n发布错误差异冒烟验证失败：{error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
