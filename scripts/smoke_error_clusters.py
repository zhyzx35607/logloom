#!/usr/bin/env python3
"""Check error clustering through the Logloom CLI with temporary JSONL logs."""

import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
DATE = "2026-12-14"
FIRST_TIME = f"{DATE}T10:00:00Z"
LAST_TIME = f"{DATE}T10:00:10Z"
NORMALIZED_MESSAGE = (
    "pooltimeouterror: connection pool exhausted status={status} "
    "at <timestamp> request_id=<request_id>"
)
REPEATED_MESSAGE = NORMALIZED_MESSAGE.format(status=503)
EMPTY_MESSAGE = "没有匹配的 ERROR、FATAL 或 CRITICAL 日志。"


def write_log(path, records):
    with path.open("w", encoding="utf-8") as log:
        for time, level, status, request_id in records:
            timestamp = f"{DATE}T{time}Z"
            record = {
                "timestamp": timestamp,
                "level": level,
                "message": (
                    f"PoolTimeoutError: connection pool exhausted status={status} "
                    f"at {timestamp} request_id={request_id}"
                ),
            }
            log.write(json.dumps(record) + "\n")


def run_cli(command, subcommand, *arguments):
    result = subprocess.run(
        [*command, subcommand, *(str(argument) for argument in arguments)],
        cwd=ROOT,
        capture_output=True,
        encoding="utf-8",
    )
    if result.returncode != 0:
        raise AssertionError(
            f"{subcommand} exited with status {result.returncode}\n"
            f"{result.stderr}{result.stdout}"
        )
    return result.stdout


def expect_equal(actual, expected, description):
    if actual != expected:
        raise AssertionError(f"{description}: expected {expected!r}, got {actual!r}")


def check_report(report, api_log, worker_log):
    expect_equal(report["total_groups"], 2, "reported cluster count")
    expect_equal(report["total_entries"], 5, "total error occurrences")
    expect_equal(len(report["groups"]), 2, "returned cluster count")

    groups = {group["normalized_message"]: group for group in report["groups"]}
    expect_equal(
        {message: group["count"] for message, group in groups.items()},
        {REPEATED_MESSAGE: 4, NORMALIZED_MESSAGE.format(status=504): 1},
        "normalized messages and occurrence counts",
    )
    group = groups[REPEATED_MESSAGE]
    expect_equal(
        (group["first_timestamp"], group["first_source"], group["first_line_number"]),
        (FIRST_TIME, str(worker_log), 2),
        "first occurrence time and location",
    )
    expect_equal(
        (group["last_timestamp"], group["last_source"], group["last_line_number"]),
        (LAST_TIME, str(api_log), 3),
        "most recent occurrence time and location",
    )
    expect_equal(
        sorted((entry["source"], entry["line_number"]) for entry in group["entries"]),
        [(str(api_log), 1), (str(api_log), 3), (str(worker_log), 2), (str(worker_log), 3)],
        "cluster member locations",
    )


def check_text_report(output, api_log, worker_log):
    prefix = f"4 | ERROR | {FIRST_TIME} | {LAST_TIME} | "
    rows = [line for line in output.splitlines() if line.startswith(prefix)]
    expect_equal(len(rows), 1, f"text rows starting with {prefix!r}\n{output}")
    for field in (f"{worker_log}:2", f"{api_log}:3", REPEATED_MESSAGE):
        if field not in rows[0]:
            raise AssertionError(f"cluster row is missing {field!r}\n{rows[0]}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=Path, help="path to a built logloom binary")
    args = parser.parse_args()
    command = [str(args.bin.resolve())] if args.bin else ["cargo", "run", "--quiet", "--"]

    with tempfile.TemporaryDirectory(prefix="logloom-error-clusters-") as directory:
        api_log = Path(directory) / "api.jsonl"
        worker_log = Path(directory) / "worker.jsonl"
        write_log(
            api_log,
            [
                ("10:00:08", "ERROR", 503, "api-a"),
                ("10:00:03", "ERROR", 504, "api-b"),
                ("10:00:10", "ERROR", 503, "api-c"),
            ],
        )
        write_log(
            worker_log,
            [
                ("09:59:59", "INFO", 503, "worker-a"),
                ("10:00:00", "ERROR", 503, "worker-b"),
                ("10:00:04", "ERROR", 503, "worker-c"),
            ],
        )

        output = run_cli(command, "error-clusters", api_log, worker_log, "--format", "json")
        check_report(json.loads(output), api_log, worker_log)

        output = run_cli(command, "error-clusters", api_log, worker_log)
        check_text_report(output, api_log, worker_log)

        empty = run_cli(command, "错误归并", api_log, worker_log, "--from", f"{DATE}T10:01:00Z")
        if EMPTY_MESSAGE not in empty:
            raise AssertionError(f"empty cluster report is missing {EMPTY_MESSAGE!r}\n{empty}")

    print("error-clusters smoke check passed")


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, KeyError, OSError, TypeError, ValueError) as error:
        print(f"error-clusters smoke check failed: {error}", file=sys.stderr)
        sys.exit(1)
