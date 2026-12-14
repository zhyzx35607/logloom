#!/usr/bin/env python3
"""Run a small end-to-end check for the ``logloom request-trail`` command."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
REQUEST_ID = "req-smoke-100"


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
    elif os.environ.get("LOGLOOM_BINARY"):
        candidates = [Path(os.environ["LOGLOOM_BINARY"])]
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


def run_request_trail(
    binary: Path,
    value: str,
    *logs: Path,
    json_output: bool = False,
) -> subprocess.CompletedProcess[str]:
    command = [str(binary), "request-trail", value, *(str(log) for log in logs)]
    if json_output:
        command.append("--json")
    return subprocess.run(
        command,
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )


def require_success(result: subprocess.CompletedProcess[str], description: str) -> str:
    if result.returncode != 0:
        raise AssertionError(
            f"{description} failed with exit code {result.returncode}:\n"
            f"stdout:\n{result.stdout}\n"
            f"stderr:\n{result.stderr}"
        )
    return result.stdout


def assert_in(output: str, expected: str) -> None:
    if expected not in output:
        raise AssertionError(f"expected {expected!r} in output:\n{output}")


def write_logs(directory: Path) -> tuple[Path, Path]:
    api_log = directory / "api.jsonl"
    worker_log = directory / "worker.log"
    api_log.write_text(
        "\n".join(
            [
                '{"timestamp":"2026-12-14T10:00:03Z","level":"INFO",'
                f'"request_id":"{REQUEST_ID}","msg":"api response"}}',
                '{"timestamp":"2026-12-14T10:00:01Z","level":"INFO",'
                f'"request_id":"{REQUEST_ID}","msg":"api received"}}',
                '{"timestamp":"2026-12-14T10:00:04Z","level":"ERROR",'
                f'"request_id":"{REQUEST_ID}0","msg":"near miss"}}',
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    worker_log.write_text(
        "\n".join(
            [
                f"2026-12-14T10:00:05Z INFO request_id={REQUEST_ID} worker finished",
                f"2026-12-14T10:00:02Z WARN request_id={REQUEST_ID} worker accepted",
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    return api_log, worker_log


def check_matching_output(output: str, api_log: Path, worker_log: Path) -> None:
    result = json.loads(output)
    if result.get("request_id") != REQUEST_ID:
        raise AssertionError(f"unexpected request ID in JSON output:\n{output}")

    events = result.get("events")
    if not isinstance(events, list) or len(events) != 4:
        raise AssertionError(f"expected four dated events:\n{output}")
    if result.get("undated_events") != []:
        raise AssertionError(f"unexpected undated events:\n{output}")

    expected_times = [
        "2026-12-14T10:00:01Z",
        "2026-12-14T10:00:02Z",
        "2026-12-14T10:00:03Z",
        "2026-12-14T10:00:05Z",
    ]
    actual_times = [event.get("timestamp") for event in events]
    if actual_times != expected_times:
        raise AssertionError(
            f"request events were not chronological:\nexpected {expected_times}\n"
            f"actual {actual_times}\n{output}"
        )

    expected_sources = [
        (str(api_log), 2),
        (str(worker_log), 2),
        (str(api_log), 1),
        (str(worker_log), 1),
    ]
    actual_sources = [(event.get("source"), event.get("line_number")) for event in events]
    if actual_sources != expected_sources:
        raise AssertionError(
            f"request event sources were unexpected:\nexpected {expected_sources}\n"
            f"actual {actual_sources}\n{output}"
        )

    if any(f"{REQUEST_ID}0" in event.get("raw", "") for event in events):
        raise AssertionError(f"near-miss request ID was included:\n{output}")

    for event in events:
        if not event.get("raw"):
            raise AssertionError(f"matched event is missing raw log text:\n{output}")


def check_missing_output(output: str) -> None:
    assert_in(output, f"请求编号：{REQUEST_ID}-missing")
    assert_in(output, "没有找到匹配日志")


def main() -> int:
    args = parse_args()
    binary = resolve_binary(args)

    with tempfile.TemporaryDirectory(prefix="logloom-request-smoke-") as temporary_dir:
        api_log, worker_log = write_logs(Path(temporary_dir))

        matching_result = run_request_trail(
            binary, REQUEST_ID, worker_log, api_log, json_output=True
        )
        matching_output = require_success(matching_result, "matching request-trail smoke check")
        check_matching_output(matching_output, api_log, worker_log)

        missing_result = run_request_trail(binary, f"{REQUEST_ID}-missing", worker_log, api_log)
        missing_output = require_success(missing_result, "missing request-trail smoke check")
        check_missing_output(missing_output)

    print("request-trail smoke check passed")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"request smoke check failed: {error}", file=sys.stderr)
        raise SystemExit(1)
