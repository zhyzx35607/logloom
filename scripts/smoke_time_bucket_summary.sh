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
    case "$logloom_bin" in
        /*) ;;
        *) logloom_bin="$PWD/$logloom_bin" ;;
    esac
else
    (cd "$repo_root" && cargo build --quiet --bin logloom)
    logloom_bin="$repo_root/target/debug/logloom"
fi

if [ ! -x "$logloom_bin" ]; then
    printf 'Logloom 二进制文件不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi

fixture="$repo_root/examples/time_bucket_summary/events.jsonl"
if [ ! -f "$fixture" ]; then
    printf '找不到时间桶摘要 fixture：%s\n' "$fixture" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-time-bucket-summary.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' 0
trap 'exit 1' HUP INT TERM

summary_output="$tmp_dir/summary.txt"
"$logloom_bin" time-bucket-summary "$fixture" --window 15m >"$summary_output"

assert_contains() {
    expected=$1
    file=$2
    if ! grep -Fq -- "$expected" "$file"; then
        printf '输出缺少预期内容：%s\n' "$expected" >&2
        cat "$file" >&2
        exit 1
    fi
}

assert_not_contains() {
    unexpected=$1
    file=$2
    if grep -Fq -- "$unexpected" "$file"; then
        printf '输出不应包含：%s\n' "$unexpected" >&2
        cat "$file" >&2
        exit 1
    fi
}

assert_contains '时间区间汇总（窗口：900 秒）' "$summary_output"
assert_contains '输入记录：10 条 | 有效时间戳：10 条 | 无有效时间戳：0 条' "$summary_output"
assert_contains '[2026-12-22T10:00:00.000Z, 2026-12-22T10:15:00.000Z) | 3 | ERROR=1, INFO=1, WARN=1 | 0 | 1' "$summary_output"
assert_contains '[2026-12-22T10:15:00.000Z, 2026-12-22T10:30:00.000Z) | 3 | ERROR=2, FATAL=1 | 0 | 3' "$summary_output"
assert_contains '[2026-12-22T10:30:00.000Z, 2026-12-22T10:45:00.000Z) | 2 | INFO=1, WARN=1 | 0 | 0' "$summary_output"
assert_contains '[2026-12-22T10:45:00.000Z, 2026-12-22T11:00:00.000Z) | 2 | ERROR=1, INFO=1 | 0 | 1' "$summary_output"
assert_contains '错误峰值：[2026-12-22T10:15:00.000Z, 2026-12-22T10:30:00.000Z)，3 条错误' "$summary_output"

additional_fixture="$tmp_dir/additional.jsonl"
printf '%s\n' '{"timestamp":"2026-12-22T10:46:00Z","level":"CRITICAL","message":"second source"}' >"$additional_fixture"
multiple_json="$tmp_dir/multiple.json"
output_notice="$tmp_dir/output-notice.txt"
"$logloom_bin" 时间区间汇总 "$fixture" "$additional_fixture" --window 15m --json --output "$multiple_json" >"$output_notice"
assert_contains '时间区间汇总已输出到' "$output_notice"
assert_contains '"input_count": 11' "$multiple_json"
assert_contains '"timestamped_count": 11' "$multiple_json"
assert_contains '"window_seconds": 900' "$multiple_json"

stdin_output="$tmp_dir/stdin.txt"
printf '%s\n' '{"timestamp":"2026-12-22T10:46:00Z","level":"ERROR","message":"stdin record"}' |
    "$logloom_bin" time-bucket-summary - --window 15m >"$stdin_output"
assert_contains '输入记录：1 条 | 有效时间戳：1 条 | 无有效时间戳：0 条' "$stdin_output"
assert_contains '[2026-12-22T10:45:00.000Z, 2026-12-22T11:00:00.000Z) | 1 | ERROR=1 | 0 | 1' "$stdin_output"

mixed_fixture="$tmp_dir/mixed.jsonl"
printf '%s\n' \
    '{"level":"ERROR","message":"missing timestamp"}' \
    '{"timestamp":"not-a-time","level":"INFO","message":"invalid timestamp"}' \
    '{"timestamp":"2026-12-22T10:02:00Z","level":"INFO","message":"valid timestamp"}' \
    >"$mixed_fixture"
mixed_output="$tmp_dir/mixed.txt"
"$logloom_bin" time-bucket-summary "$mixed_fixture" --window 15m >"$mixed_output"
assert_contains '输入记录：3 条 | 有效时间戳：1 条 | 无有效时间戳：2 条' "$mixed_output"
assert_contains '[2026-12-22T10:00:00.000Z, 2026-12-22T10:15:00.000Z) | 1 | INFO=1 | 0 | 0' "$mixed_output"
assert_not_contains '没有可汇总的时间区间' "$mixed_output"

untimestamped_fixture="$tmp_dir/untimestamped.jsonl"
printf '%s\n' \
    '{"level":"ERROR","message":"missing timestamp"}' \
    '{"timestamp":"not-a-time","level":"INFO","message":"invalid timestamp"}' \
    >"$untimestamped_fixture"

empty_output="$tmp_dir/no-valid-timestamps.txt"
"$logloom_bin" time-bucket-summary "$untimestamped_fixture" --window 15m >"$empty_output"
assert_contains '输入记录：2 条 | 有效时间戳：0 条 | 无有效时间戳：2 条' "$empty_output"
assert_contains '没有可汇总的时间区间：未发现可解析的日志时间戳。' "$empty_output"

overwrite_error="$tmp_dir/overwrite-error.txt"
if "$logloom_bin" time-bucket-summary "$fixture" --output "$fixture" >"$tmp_dir/overwrite-output.txt" 2>"$overwrite_error"; then
    printf '时间区间汇总不应覆盖输入日志。\n' >&2
    exit 1
fi
assert_contains '时间区间汇总输出文件不能覆盖输入日志' "$overwrite_error"

printf '通过：真实 Logloom CLI 验证时间桶计数、错误峰值、多输入、标准输入与无效时间戳。\n'
