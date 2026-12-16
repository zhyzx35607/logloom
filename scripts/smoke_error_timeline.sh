#!/bin/sh
set -eu

script_dir=$(CDPATH= cd "$(dirname "$0")" && pwd)
repo_root=$(CDPATH= cd "$script_dir/.." && pwd)

if [ "$#" -gt 1 ]; then
    printf '用法：%s [logloom 二进制文件]\n' "$0" >&2
    exit 2
fi

if [ "$#" -eq 1 ]; then
    logloom_bin=$1
elif [ -n "${LOGLOOM_BIN:-}" ]; then
    logloom_bin=$LOGLOOM_BIN
else
    target_dir=${CARGO_TARGET_DIR:-target}
    case "$target_dir" in
        /*) ;;
        *) target_dir="$repo_root/$target_dir" ;;
    esac
    if [ -x "$target_dir/debug/logloom" ]; then
        logloom_bin="$target_dir/debug/logloom"
    elif [ -x "$target_dir/release/logloom" ]; then
        logloom_bin="$target_dir/release/logloom"
    else
        printf '未找到 Logloom 可执行文件。请传入二进制路径、设置 LOGLOOM_BIN，或先构建 target/debug/logloom / target/release/logloom。\n' >&2
        exit 1
    fi
fi

case "$logloom_bin" in
    /*) ;;
    *) logloom_bin="$PWD/$logloom_bin" ;;
esac
if [ ! -x "$logloom_bin" ]; then
    printf 'Logloom 二进制文件不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf '错误时间线冒烟验证需要 python3。\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-error-timeline.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' 0

python3 - "$logloom_bin" "$tmp_dir" <<'PY'
import json
import shlex
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path


binary = Path(sys.argv[1]).resolve()
directory = Path(sys.argv[2]).resolve()
log_path = directory / "errors.jsonl"
lines = [
    '{"timestamp":"2024-01-01T10:00:00Z","level":"WARN","message":"ignored warning"}',
    '{"timestamp":"2024-01-01T10:00:01Z","level":"ERROR","message":"database unavailable"}',
    '{"timestamp":"2024-01-01T10:04:59Z","level":"FATAL","message":"worker crashed"}',
    '{"level":"CRITICAL","message":"timestamp missing"}',
    '{"timestamp":"2024-01-01T10:00:02Z","level":"INFO","message":"ignored info"}',
    '{"timestamp":"2024-01-01T10:05:00Z","level":"CRITICAL","message":"cache unavailable"}',
    '{"timestamp":"2024-01-01T10:05:01Z","level":"ERROR","message":"after range"}',
    '{"timestamp":"2024-01-01T10:00:00Z","level":"ERROR","message":"before range"}',
]
log_path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def run_command(*arguments):
    command = [str(binary), *(str(argument) for argument in arguments)]
    print(f"+ {shlex.join(command)}", flush=True)
    result = subprocess.run(command, cwd=directory, capture_output=True, text=True)
    if result.returncode != 0:
        raise AssertionError(
            f"Logloom CLI exited with code {result.returncode}:\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result.stdout


def check_records(records, expected_lines):
    assert isinstance(records, list) and len(records) == len(expected_lines), (
        f"incorrect records for source lines {expected_lines!r}: {records!r}"
    )
    for record, line_number in zip(records, expected_lines, strict=True):
        raw = lines[line_number - 1]
        assert record.get("source") == str(log_path), f"incorrect source location: {record!r}"
        assert record.get("line_number") == line_number, f"incorrect line number: {record!r}"
        assert record.get("raw") == raw, f"raw log line changed: {record!r}"
        assert record.get("level") == json.loads(raw)["level"], f"incorrect error level: {record!r}"
        context = run_command(
            "context", "--file", record["source"], "--line", record["line_number"],
            "--before", 1, "--after", 1,
        )
        expected_context = [
            f"{log_path}:{number}: {'>' if number == line_number else ' '} {lines[number - 1]}"
            for number in range(max(1, line_number - 1), min(len(lines), line_number + 1) + 1)
        ]
        assert context.splitlines() == expected_context, (
            f"context did not locate source line {line_number}: {context!r}"
        )


cases = [
    ([], [[8, 2, 3], [6, 7]], [4]),
    (["--from", "2024-01-01T10:00:01Z", "--to", "2024-01-01T10:05:00Z"], [[2, 3], [6]], []),
]
start = datetime(2024, 1, 1, 10, tzinfo=timezone.utc).timestamp()
for filters, expected_buckets, expected_untimestamped in cases:
    output = run_command("error-timeline", log_path, "--window", "5m", "--format", "json", *filters)
    try:
        timeline = json.loads(output)
    except json.JSONDecodeError as error:
        raise AssertionError(f"error-timeline did not return valid JSON: {output!r}") from error

    expected_timestamped = sum(len(bucket) for bucket in expected_buckets)
    assert timeline.get("window_seconds") == 300, f"incorrect window: {timeline!r}"
    assert timeline.get("matched_count") == expected_timestamped + len(expected_untimestamped), (
        f"incorrect total error count: {timeline!r}"
    )
    assert timeline.get("timestamped_count") == expected_timestamped, (
        f"incorrect timestamped error count: {timeline!r}"
    )
    assert timeline.get("untimestamped_count") == len(expected_untimestamped), (
        f"incorrect untimestamped error count: {timeline!r}"
    )
    buckets = timeline.get("buckets")
    assert isinstance(buckets, list) and len(buckets) == len(expected_buckets), (
        f"expected two 5-minute buckets: {timeline!r}"
    )
    for index, (bucket, expected_lines) in enumerate(zip(buckets, expected_buckets, strict=True)):
        assert bucket.get("bucket_start") == start + index * 300, f"incorrect bucket start: {bucket!r}"
        assert bucket.get("bucket_end") == start + (index + 1) * 300, f"incorrect bucket end: {bucket!r}"
        assert bucket.get("count") == len(expected_lines), f"incorrect bucket count: {bucket!r}"
        check_records(bucket.get("records"), expected_lines)
    check_records(timeline.get("untimestamped_records"), expected_untimestamped)

print("Error timeline smoke check passed: two buckets, inclusive bounds, and source context validated.")
PY
