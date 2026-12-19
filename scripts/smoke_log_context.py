#!/usr/bin/env python3
"""Run end-to-end checks for Logloom context and diagnostic exports."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "binary",
        nargs="?",
        type=Path,
        help="path to the logloom binary (defaults to LOGLOOM_BINARY or target/*/logloom)",
    )
    parser.add_argument(
        "--binary",
        dest="binary_option",
        type=Path,
        help="path to the logloom binary (alternative to the positional argument)",
    )
    return parser.parse_args()


def resolve_binary(args: argparse.Namespace) -> Path:
    configured = args.binary_option or args.binary
    if args.binary_option is not None and args.binary is not None:
        raise SystemExit("只能通过位置参数或 --binary 指定一次二进制路径")

    if configured is not None:
        candidates = [configured]
    elif os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN"):
        candidates = [Path(os.environ.get("LOGLOOM_BINARY") or os.environ["LOGLOOM_BIN"])]
    else:
        target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target_dir.is_absolute():
            target_dir = ROOT / target_dir
        binary_name = "logloom.exe" if os.name == "nt" else "logloom"
        candidates = [
            target_dir / "debug" / binary_name,
            target_dir / "release" / binary_name,
        ]

    for candidate in candidates:
        if not candidate.is_absolute():
            candidate = Path.cwd() / candidate
        candidate = candidate.resolve()
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate

    searched = ", ".join(str(candidate) for candidate in candidates)
    raise SystemExit(
        f"找不到可执行的 logloom 二进制文件（已查找：{searched}）。"
        "请先运行 cargo build，或传入二进制路径。"
    )


def run_command(binary: Path, *arguments: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(binary), *arguments],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )


def require_success(
    result: subprocess.CompletedProcess[str], description: str
) -> str:
    if result.returncode != 0:
        raise AssertionError(
            f"{description} failed with exit code {result.returncode}:\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result.stdout


def assert_contains(output: str, expected: str) -> None:
    if expected not in output:
        raise AssertionError(f"expected {expected!r} in output:\n{output}")


def make_record(
    timestamp: str, level: str, service: str, message: str, *, service_field: str = "service.name"
) -> str:
    return json.dumps(
        {
            "timestamp": timestamp,
            "level": level,
            service_field: service,
            "message": message,
        },
        ensure_ascii=False,
        separators=(",", ":"),
    )


def write_logs(directory: Path) -> tuple[Path, Path, list[str], list[str]]:
    api_log = directory / "api.jsonl"
    worker_log = directory / "worker.jsonl"
    api_rows = [
        make_record("2026-12-15T10:00:01Z", "ERROR", "api", "api first failure"),
        make_record("2026-12-15T10:00:02Z", "INFO", "api", "api after first"),
        make_record("2026-12-15T10:00:03Z", "INFO", "api", "api before middle"),
        make_record(
            "2026-12-15T10:00:04Z", "ERROR", "checkout", "needle payment failed"
        ),
        make_record("2026-12-15T10:00:05Z", "INFO", "api", "api after middle"),
        make_record("2026-12-15T10:00:06Z", "INFO", "api", "api before last"),
        make_record("2026-12-15T10:00:07Z", "ERROR", "api", "api last failure"),
    ]
    worker_rows = [
        make_record(
            "2026-12-15T10:00:08Z",
            "INFO",
            "worker",
            "worker source boundary sentinel",
            service_field="service",
        ),
        make_record(
            "2026-12-15T10:00:09Z",
            "INFO",
            "worker",
            "worker before hit",
            service_field="service",
        ),
        make_record(
            "2026-12-15T10:00:10Z",
            "ERROR",
            "worker",
            "worker failure",
            service_field="service",
        ),
        make_record(
            "2026-12-15T10:00:11Z",
            "INFO",
            "worker",
            "worker after hit",
            service_field="service",
        ),
    ]
    api_log.write_text("\n".join(api_rows) + "\n", encoding="utf-8")
    worker_log.write_text("\n".join(worker_rows) + "\n", encoding="utf-8")
    return api_log, worker_log, api_rows, worker_rows


def check_filtered_context(
    binary: Path,
    api_log: Path,
    worker_log: Path,
    api_rows: list[str],
    worker_rows: list[str],
) -> None:
    result = run_command(
        binary,
        str(api_log),
        str(worker_log),
        "--level",
        "ERROR",
        "--context-before",
        "1",
        "--context-after",
        "1",
    )
    output = require_success(result, "filtered context check")
    expected_rows = [
        f"{api_log}:1: > {api_rows[0]}",
        f"{api_log}:2:   {api_rows[1]}",
        f"{api_log}:3:   {api_rows[2]}",
        f"{api_log}:4: > {api_rows[3]}",
        f"{api_log}:5:   {api_rows[4]}",
        f"{api_log}:6:   {api_rows[5]}",
        f"{api_log}:7: > {api_rows[6]}",
        f"{worker_log}:2:   {worker_rows[1]}",
        f"{worker_log}:3: > {worker_rows[2]}",
        f"{worker_log}:4:   {worker_rows[3]}",
    ]
    actual_rows = [
        line
        for line in output.splitlines()
        if line.startswith(f"{api_log}:") or line.startswith(f"{worker_log}:")
    ]
    if actual_rows != expected_rows:
        raise AssertionError(
            "filtered context rows had incorrect content, source/line labels, "
            f"markers, bounds, or order:\nexpected {expected_rows!r}\n"
            f"actual {actual_rows!r}\nfull output:\n{output}"
        )
    if "worker source boundary sentinel" in output:
        raise AssertionError(f"context crossed from one source into another:\n{output}")


def check_single_line_context(
    binary: Path, api_log: Path, api_rows: list[str], line: int, expected_lines: list[int]
) -> None:
    result = run_command(
        binary,
        "context",
        "--file",
        str(api_log),
        "--line",
        str(line),
        "--before",
        "1",
        "--after",
        "1",
    )
    output = require_success(result, f"single-line context check for line {line}")
    expected_rows = [
        f"{api_log}:{number}: {'>' if number == line else ' '} {api_rows[number - 1]}"
        for number in expected_lines
    ]
    actual_rows = [line for line in output.splitlines() if line.startswith(f"{api_log}:")]
    if actual_rows != expected_rows:
        raise AssertionError(
            f"context around line {line} was incorrect:\nexpected {expected_rows!r}\n"
            f"actual {actual_rows!r}\nfull output:\n{output}"
        )


def check_jsonl_export(
    binary: Path,
    api_log: Path,
    worker_log: Path,
    output_path: Path,
    api_rows: list[str],
    worker_rows: list[str],
) -> None:
    result = run_command(
        binary,
        "export",
        str(api_log),
        str(worker_log),
        "--format",
        "jsonl",
        "--output",
        str(output_path),
        "--level",
        "ERROR",
    )
    require_success(result, "JSONL export check")
    exported_rows = [json.loads(line) for line in output_path.read_text(encoding="utf-8").splitlines()]
    expected = [
        (api_log, 1, "2026-12-15T10:00:01Z", "api first failure", api_rows[0], "service.name", "api"),
        (api_log, 4, "2026-12-15T10:00:04Z", "needle payment failed", api_rows[3], "service.name", "checkout"),
        (api_log, 7, "2026-12-15T10:00:07Z", "api last failure", api_rows[6], "service.name", "api"),
        (worker_log, 3, "2026-12-15T10:00:10Z", "worker failure", worker_rows[2], "service", "worker"),
    ]
    if len(exported_rows) != len(expected):
        raise AssertionError(f"expected four exported error records:\n{exported_rows!r}")
    for actual, (source, line_number, timestamp, message, raw, service_key, service) in zip(
        exported_rows, expected, strict=True
    ):
        actual_expected = {
            "source": str(source),
            "line_number": line_number,
            "timestamp": timestamp,
            "message": message,
            "raw": raw,
        }
        for key, value in actual_expected.items():
            if actual.get(key) != value:
                raise AssertionError(
                    f"JSONL {key} was incorrect; expected {value!r}, got {actual.get(key)!r}:\n"
                    f"{actual!r}"
                )
        if actual.get("fields", {}).get(service_key) != service:
            raise AssertionError(f"JSONL service field was incorrect:\n{actual!r}")


def check_markdown_export(
    binary: Path, api_log: Path, output_path: Path, api_rows: list[str]
) -> None:
    result = run_command(
        binary,
        "diagnostic-export",
        str(api_log),
        "--output",
        str(output_path),
        "--query",
        "needle",
        "--level",
        "ERROR",
        "--before",
        "1",
        "--after",
        "1",
    )
    require_success(result, "Markdown diagnostic export check")
    markdown = output_path.read_text(encoding="utf-8")
    for line_number, label, timestamp, service, raw in (
        (3, "上下文", "2026-12-15T10:00:03Z", "api", api_rows[2]),
        (4, "命中", "2026-12-15T10:00:04Z", "checkout", api_rows[3]),
        (5, "上下文", "2026-12-15T10:00:05Z", "api", api_rows[4]),
    ):
        for expected in (
            f"#### {label} — `{api_log.name}`:{line_number}",
            f"- 时间戳 `{timestamp}`",
            f"- 服务 `{service}`",
            raw,
        ):
            assert_contains(markdown, expected)
    assert_contains(markdown, "- 命中行数 1")
    if f"#### 命中 — `{api_log.name}`:3" in markdown or f"#### 命中 — `{api_log.name}`:5" in markdown:
        raise AssertionError(f"Markdown context lines were mislabeled as matches:\n{markdown}")
    if str(api_log.parent) in markdown:
        raise AssertionError(f"Markdown exposed the source directory:\n{markdown}")


def main() -> int:
    args = parse_args()
    binary = resolve_binary(args)

    with tempfile.TemporaryDirectory(prefix="logloom-context-smoke-") as temporary_dir:
        directory = Path(temporary_dir)
        api_log, worker_log, api_rows, worker_rows = write_logs(directory)
        original_contents = {
            api_log: api_log.read_bytes(),
            worker_log: worker_log.read_bytes(),
        }

        check_filtered_context(binary, api_log, worker_log, api_rows, worker_rows)
        check_single_line_context(binary, api_log, api_rows, 1, [1, 2])
        check_single_line_context(binary, api_log, api_rows, 4, [3, 4, 5])
        check_single_line_context(binary, api_log, api_rows, 7, [6, 7])
        check_jsonl_export(binary, api_log, worker_log, directory / "export.jsonl", api_rows, worker_rows)
        check_markdown_export(binary, api_log, directory / "diagnostic.md", api_rows)

        for path, original in original_contents.items():
            if path.read_bytes() != original:
                raise AssertionError(f"input log was modified by a smoke command: {path}")

    print("log context smoke check passed")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"log context smoke check failed: {error}", file=sys.stderr)
        raise SystemExit(1)
