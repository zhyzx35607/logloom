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
    printf '错误趋势冒烟验证需要 python3。\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-error-trend.XXXXXX")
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
empty_path = directory / "empty.jsonl"
lines = [
    '{"timestamp":"2026-12-10T10:05:00Z","level":"ERROR","message":"DatabaseError: database unavailable request_id=1"}',
    '{"timestamp":"2026-12-10T10:35:00Z","level":"ERROR","message":"DatabaseError: database unavailable request_id=2"}',
    '{"timestamp":"2026-12-10T10:45:00Z","level":"CRITICAL","message":"CacheError: cache unavailable"}',
    '{"timestamp":"2026-12-10T11:05:00Z","level":"FATAL","message":"WorkerError: worker crashed"}',
    '{"timestamp":"2026-12-10T12:20:00Z","level":"ERROR","message":"DatabaseError: database unavailable request_id=3"}',
    '{"timestamp":"2026-12-11T10:20:00Z","level":"ERROR","message":"DatabaseError: database unavailable request_id=4"}',
    '{"timestamp":"2026-12-11T10:25:00Z","level":"WARN","message":"ignored warning"}',
    '{"timestamp":"not-a-time-smoke","level":"ERROR","message":"ClockError: clock value could not be parsed"}',
    '{"timestamp":"2026-12-11T10:30:00Z","level":"ERROR","message":"DatabaseError: database unavailable request_id=5"}',
    '{"timestamp":"2026-12-11T11:15:00Z","level":"INFO","message":"ignored info"}',
]
log_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
empty_path.write_text("", encoding="utf-8")


def run_command(*arguments):
    command = [str(binary), "error-trend", *(str(argument) for argument in arguments)]
    print(f"+ {shlex.join(command)}", flush=True)
    result = subprocess.run(command, cwd=directory, capture_output=True, text=True)
    if result.returncode != 0:
        raise AssertionError(
            f"Logloom CLI exited with code {result.returncode}:\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result.stdout


def run_json(*arguments):
    output = run_command(log_path, *arguments, "--format", "json")
    try:
        report = json.loads(output)
    except json.JSONDecodeError as error:
        raise AssertionError(f"error-trend did not return valid JSON: {output!r}") from error
    assert isinstance(report, dict), f"error-trend JSON is not an object: {report!r}"
    return report


def epoch(value):
    return datetime.fromisoformat(value.replace("Z", "+00:00")).timestamp()


def check_buckets(report, expected):
    buckets = report.get("buckets")
    assert isinstance(buckets, list) and len(buckets) == len(expected), (
        f"incorrect bucket count: {report!r}"
    )
    window = report["window_seconds"]
    for bucket, (start_text, count, first_text, last_text) in zip(buckets, expected, strict=True):
        start = epoch(start_text)
        assert bucket.get("bucket_start") == start, f"incorrect bucket start: {bucket!r}"
        assert bucket.get("bucket_end") == start + window, f"incorrect bucket end: {bucket!r}"
        assert bucket.get("first_timestamp") == epoch(first_text), (
            f"incorrect first timestamp: {bucket!r}"
        )
        assert bucket.get("last_timestamp") == epoch(last_text), (
            f"incorrect last timestamp: {bucket!r}"
        )
        assert bucket.get("count") == count, f"incorrect bucket total: {bucket!r}"


hourly = run_json("--window", "1h")
assert hourly.get("window_seconds") == 3600, f"incorrect hourly window: {hourly!r}"
assert hourly.get("input_count") == 10, f"incorrect hourly input total: {hourly!r}"
assert hourly.get("matched_count") == 8, f"incorrect hourly matched total: {hourly!r}"
assert hourly.get("timestamped_count") == 7, f"incorrect hourly timestamped total: {hourly!r}"
assert hourly.get("untimestamped_count") == 1, f"incorrect hourly untimestamped total: {hourly!r}"
check_buckets(
    hourly,
    [
        ("2026-12-10T10:00:00Z", 3, "2026-12-10T10:05:00Z", "2026-12-10T10:45:00Z"),
        ("2026-12-10T11:00:00Z", 1, "2026-12-10T11:05:00Z", "2026-12-10T11:05:00Z"),
        ("2026-12-10T12:00:00Z", 1, "2026-12-10T12:20:00Z", "2026-12-10T12:20:00Z"),
        ("2026-12-11T10:00:00Z", 2, "2026-12-11T10:20:00Z", "2026-12-11T10:30:00Z"),
    ],
)
peak = hourly.get("peak_window")
assert peak == {
    "bucket_start": epoch("2026-12-10T10:00:00Z"),
    "bucket_end": epoch("2026-12-10T11:00:00Z"),
    "count": 3,
}, f"incorrect peak window: {peak!r}"
top_errors = hourly.get("top_errors")
assert isinstance(top_errors, list) and top_errors, f"missing top errors: {hourly!r}"
assert top_errors[0].get("rank") == 1, f"top errors are not ranked: {top_errors!r}"
assert top_errors[0].get("error_type") == "DatabaseError", f"incorrect top error: {top_errors!r}"
assert top_errors[0].get("levels") == ["ERROR"], f"incorrect top error levels: {top_errors!r}"
assert top_errors[0].get("count") == 5, f"incorrect top error count: {top_errors!r}"
assert "database unavailable" in top_errors[0].get("message", ""), (
    f"top error message missing: {top_errors!r}"
)

daily = run_json("--window", "1d")
assert daily.get("window_seconds") == 86400, f"incorrect daily window: {daily!r}"
assert daily.get("matched_count") == 8, f"incorrect daily matched total: {daily!r}"
check_buckets(
    daily,
    [
        ("2026-12-10T00:00:00Z", 5, "2026-12-10T10:05:00Z", "2026-12-10T12:20:00Z"),
        ("2026-12-11T00:00:00Z", 2, "2026-12-11T10:20:00Z", "2026-12-11T10:30:00Z"),
    ],
)

custom = run_json("--window", "30m")
assert custom.get("window_seconds") == 1800, f"incorrect custom window: {custom!r}"
assert custom.get("matched_count") == 8, f"incorrect custom matched total: {custom!r}"
check_buckets(
    custom,
    [
        ("2026-12-10T10:00:00Z", 1, "2026-12-10T10:05:00Z", "2026-12-10T10:05:00Z"),
        ("2026-12-10T10:30:00Z", 2, "2026-12-10T10:35:00Z", "2026-12-10T10:45:00Z"),
        ("2026-12-10T11:00:00Z", 1, "2026-12-10T11:05:00Z", "2026-12-10T11:05:00Z"),
        ("2026-12-10T12:00:00Z", 1, "2026-12-10T12:20:00Z", "2026-12-10T12:20:00Z"),
        ("2026-12-11T10:00:00Z", 1, "2026-12-11T10:20:00Z", "2026-12-11T10:20:00Z"),
        ("2026-12-11T10:30:00Z", 1, "2026-12-11T10:30:00Z", "2026-12-11T10:30:00Z"),
    ],
)

filtered = run_json(
    "--window", "1h", "--level", "FATAL",
    "--from", "2026-12-10T11:05:00Z", "--to", "2026-12-10T11:05:00Z",
)
assert filtered.get("matched_count") == 1, f"level/date filter missed matching record: {filtered!r}"
assert filtered.get("timestamped_count") == 1, f"level/date filter bucket total is wrong: {filtered!r}"
assert len(filtered.get("buckets", [])) == 1 and filtered["buckets"][0].get("count") == 1, (
    f"level/date filter returned incorrect buckets: {filtered!r}"
)
assert len(filtered.get("top_errors", [])) == 1, f"level/date filter top error is wrong: {filtered!r}"
assert filtered["top_errors"][0].get("error_type") == "WorkerError", (
    f"level/date filter returned the wrong error: {filtered!r}"
)

level_only = run_json("--window", "1h", "--level", "CRITICAL")
assert level_only.get("matched_count") == 1, f"level-only filter returned wrong total: {level_only!r}"
assert level_only.get("timestamped_count") == 1, f"level-only filter returned wrong buckets: {level_only!r}"
assert len(level_only.get("buckets", [])) == 1 and level_only["buckets"][0].get("count") == 1, (
    f"level-only filter returned incorrect buckets: {level_only!r}"
)
assert len(level_only.get("top_errors", [])) == 1, f"level-only filter returned wrong errors: {level_only!r}"
assert level_only["top_errors"][0].get("error_type") == "CacheError", (
    f"level-only filter returned the wrong error: {level_only!r}"
)

date_only = run_json(
    "--window", "1h", "--from", "2026-12-11", "--to", "2026-12-11",
)
assert date_only.get("matched_count") == 2, f"date-only filter returned wrong total: {date_only!r}"
assert date_only.get("timestamped_count") == 2, f"date-only filter returned wrong bucket total: {date_only!r}"
assert len(date_only.get("buckets", [])) == 1 and date_only["buckets"][0].get("count") == 2, (
    f"date-only filter returned incorrect buckets: {date_only!r}"
)
assert len(date_only.get("top_errors", [])) == 1, f"date-only filter returned wrong errors: {date_only!r}"
assert date_only["top_errors"][0].get("error_type") == "DatabaseError", (
    f"date-only filter returned the wrong error: {date_only!r}"
)
assert date_only["top_errors"][0].get("count") == 2, (
    f"date-only filter returned wrong error count: {date_only!r}"
)

no_match = run_json(
    "--window", "1h", "--level", "ERROR",
    "--from", "2026-12-12", "--to", "2026-12-12",
)
assert no_match.get("matched_count") == 0, f"date filter should have no matches: {no_match!r}"
assert no_match.get("input_count") == 10, f"no-match report lost the input total: {no_match!r}"
assert no_match.get("timestamped_count") == 0, f"no-match timestamp total is not zero: {no_match!r}"
assert no_match.get("untimestamped_count") == 0, f"no-match untimestamped total is not zero: {no_match!r}"
assert no_match.get("buckets") == [], f"no-match report has buckets: {no_match!r}"
assert no_match.get("peak_window") is None, f"no-match report has a peak: {no_match!r}"
assert no_match.get("top_errors") == [], f"no-match report has top errors: {no_match!r}"

empty_output = run_command(empty_path, "--window", "1h", "--format", "json")
try:
    empty = json.loads(empty_output)
except json.JSONDecodeError as error:
    raise AssertionError(f"empty input did not return valid JSON: {empty_output!r}") from error
assert empty.get("matched_count") == 0 and empty.get("buckets") == [], (
    f"empty input returned non-empty results: {empty!r}"
)
assert empty.get("input_count") == 0, f"empty input was not identified: {empty!r}"
assert empty.get("timestamped_count") == 0 and empty.get("untimestamped_count") == 0, (
    f"empty input returned non-zero totals: {empty!r}"
)
assert empty.get("peak_window") is None and empty.get("top_errors") == [], (
    f"empty input should have no peak or top errors: {empty!r}"
)
assert empty.get("untimestamped_records") == [], f"empty input has untimestamped records: {empty!r}"

untimestamped = hourly.get("untimestamped_records")
assert isinstance(untimestamped, list) and len(untimestamped) == 1, (
    f"missing unparseable timestamp record: {hourly!r}"
)
record = untimestamped[0]
assert record.get("source") == str(log_path), f"incorrect unparseable record source: {record!r}"
assert record.get("line_number") == 8, f"incorrect unparseable record line: {record!r}"
assert record.get("raw") == lines[7], f"unparseable raw log line changed: {record!r}"
assert record.get("original_timestamp") == "not-a-time-smoke", (
    f"original unparseable timestamp was not preserved: {record!r}"
)
assert record.get("level") == "ERROR", f"incorrect unparseable record level: {record!r}"

table = run_command(log_path, "--window", "1h", "--top", "2", "--format", "table")
table_lines = table.splitlines()
assert "匹配错误：8 条 | 已分桶：7 条 | 无法解析时间戳：1 条" in table_lines, (
    f"table output omitted exact totals: {table!r}"
)
assert (
    "峰值窗口：[2026-12-10T10:00:00.000Z, 2026-12-10T11:00:00.000Z)，3 条"
    in table_lines
), f"table output omitted the exact peak window: {table!r}"
assert (
    "[2026-12-10T10:00:00.000Z, 2026-12-10T11:00:00.000Z) | 3 | "
    "2026-12-10T10:05:00.000Z | 2026-12-10T10:45:00.000Z"
    in table_lines
), f"table output omitted the exact hourly bucket: {table!r}"
assert any(
    line.startswith(f"1 | ERROR | DatabaseError | 5 | {log_path}:1 | ")
    and "database unavailable" in line
    for line in table_lines
), f"table output omitted the leading error row: {table!r}"
assert f"{log_path}:8 | not-a-time-smoke | ERROR | {lines[7]}" in table_lines, (
    f"table output omitted the unparseable record details: {table!r}"
)

no_match_table = run_command(
    log_path, "--window", "1h", "--level", "ERROR",
    "--from", "2026-12-12", "--to", "2026-12-12", "--format", "table",
)
no_match_table_lines = no_match_table.splitlines()
for expected_line in (
    "匹配错误：0 条 | 已分桶：0 条 | 无法解析时间戳：0 条",
    "没有符合筛选条件的错误记录。输入日志共 10 条。",
    "峰值窗口：无可分桶的错误记录",
    "无时间窗口数据",
    "无匹配错误",
):
    assert expected_line in no_match_table_lines, (
        f"no-match table omitted {expected_line!r}: {no_match_table!r}"
    )

empty_table = run_command(empty_path, "--window", "1h", "--format", "table")
empty_table_lines = empty_table.splitlines()
for expected_line in (
    "匹配错误：0 条 | 已分桶：0 条 | 无法解析时间戳：0 条",
    "输入日志为空。",
    "峰值窗口：无可分桶的错误记录",
    "无时间窗口数据",
    "无匹配错误",
):
    assert expected_line in empty_table_lines, (
        f"empty-input table omitted {expected_line!r}: {empty_table!r}"
    )

print("Error trend smoke check passed: windows, filters, rankings, JSON, table, and empty cases validated.")
PY
