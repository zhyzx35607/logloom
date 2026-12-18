#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (( $# > 1 )); then
    printf '用法：%s [logloom 可执行文件]\n' "${0##*/}" >&2
    exit 2
fi

if (( $# == 1 )); then
    logloom_bin=$1
elif [[ -n ${LOGLOOM_BIN:-} ]]; then
    logloom_bin=$LOGLOOM_BIN
else
    target_dir=${CARGO_TARGET_DIR:-target}
    if [[ $target_dir != /* ]]; then
        target_dir="$repo_root/$target_dir"
    fi
    if [[ -x "$target_dir/debug/logloom" ]]; then
        logloom_bin="$target_dir/debug/logloom"
    elif [[ -x "$target_dir/release/logloom" ]]; then
        logloom_bin="$target_dir/release/logloom"
    else
        printf '未找到 Logloom 可执行文件。请设置 LOGLOOM_BIN，或构建 target/debug/logloom / target/release/logloom。\n' >&2
        exit 1
    fi
fi

if [[ $logloom_bin != /* ]]; then
    logloom_bin="$PWD/$logloom_bin"
fi
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom 文件不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-error-events.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT
log_file="$tmp_dir/service.log"
output="$tmp_dir/events.txt"
filtered_output="$tmp_dir/filtered-events.txt"
empty_output="$tmp_dir/empty.txt"
stdin_output="$tmp_dir/stdin-events.txt"

cat >"$log_file" <<'LOG'
2026-12-17T10:00:00Z INFO ordinary-info-before-smoke: service started
2026-12-17T10:00:01Z ERROR standalone-error-smoke: database unavailable
2026-12-17T10:00:01Z ERROR adjacent-error-one-smoke: cache unavailable
2026-12-17T10:00:01Z ERROR adjacent-error-two-smoke: queue unavailable
2026-12-17T10:00:01Z INFO ordinary-info-separator-smoke: separating errors and traceback
2026-12-17T10:00:01Z ERROR early-time-filter-control-smoke: traceback-smoke-invalid-value
2026-12-17T10:00:02Z ERROR traceback-header-smoke: request failed
Traceback (most recent call last):
  File "/srv/worker.py", line 17, in parse
    return int(value)
  File "/srv/worker.py", line 8, in load
    return payload.strip()
ValueError: traceback-smoke-invalid-value
2026-12-17T10:00:02Z ERROR query-filter-control-smoke: unrelated failure
2026-12-17T10:00:02Z FATAL level-filter-control-smoke: traceback-smoke-invalid-value
2026-12-17T10:00:04Z ERROR time-filter-control-smoke: traceback-smoke-invalid-value
2026-12-17T10:00:03Z INFO ordinary-info-after-smoke: request completed
LOG

"$logloom_bin" error-events "$log_file" >"$output"

assert_contains() {
    local file=$1
    local expected=$2
    if ! grep -Fq -- "$expected" "$file"; then
        printf '预期输出包含 %s。完整输出：\n' "$expected" >&2
        cat "$file" >&2
        exit 1
    fi
}

assert_exact_output() {
    local file=$1
    if ! diff -u --label '预期输出' --label '实际输出' - "$file" >&2; then
        printf '输出的完整原文、顺序、缩进或定位与预期不一致：%s\n' "$file" >&2
        exit 1
    fi
}

assert_full_output() {
    local file=$1
    local source=$2
    assert_exact_output "$file" <<EXPECTED
错误事件（8 条）：

$source:2 [ERROR] 2026-12-17T10:00:01Z ERROR standalone-error-smoke: database unavailable
2026-12-17T10:00:01Z ERROR standalone-error-smoke: database unavailable

$source:3 [ERROR] 2026-12-17T10:00:01Z ERROR adjacent-error-one-smoke: cache unavailable
2026-12-17T10:00:01Z ERROR adjacent-error-one-smoke: cache unavailable

$source:4 [ERROR] 2026-12-17T10:00:01Z ERROR adjacent-error-two-smoke: queue unavailable
2026-12-17T10:00:01Z ERROR adjacent-error-two-smoke: queue unavailable

$source:6 [ERROR] 2026-12-17T10:00:01Z ERROR early-time-filter-control-smoke: traceback-smoke-invalid-value
2026-12-17T10:00:01Z ERROR early-time-filter-control-smoke: traceback-smoke-invalid-value

$source:7-13 [ERROR] ValueError: traceback-smoke-invalid-value
2026-12-17T10:00:02Z ERROR traceback-header-smoke: request failed
Traceback (most recent call last):
  File "/srv/worker.py", line 17, in parse
    return int(value)
  File "/srv/worker.py", line 8, in load
    return payload.strip()
ValueError: traceback-smoke-invalid-value

$source:14 [ERROR] 2026-12-17T10:00:02Z ERROR query-filter-control-smoke: unrelated failure
2026-12-17T10:00:02Z ERROR query-filter-control-smoke: unrelated failure

$source:15 [FATAL] 2026-12-17T10:00:02Z FATAL level-filter-control-smoke: traceback-smoke-invalid-value
2026-12-17T10:00:02Z FATAL level-filter-control-smoke: traceback-smoke-invalid-value

$source:16 [ERROR] 2026-12-17T10:00:04Z ERROR time-filter-control-smoke: traceback-smoke-invalid-value
2026-12-17T10:00:04Z ERROR time-filter-control-smoke: traceback-smoke-invalid-value
EXPECTED
}

assert_contains "$output" '错误事件（8 条）：'
assert_contains "$output" "$log_file:2"
assert_contains "$output" "$log_file:3"
assert_contains "$output" "$log_file:4"
assert_contains "$output" "$log_file:6"
assert_contains "$output" "$log_file:7-13"
assert_contains "$output" 'traceback-header-smoke: request failed'
assert_contains "$output" 'Traceback (most recent call last):'
assert_contains "$output" 'File "/srv/worker.py", line 17, in parse'
assert_contains "$output" 'return int(value)'
assert_contains "$output" 'File "/srv/worker.py", line 8, in load'
assert_contains "$output" 'return payload.strip()'
assert_contains "$output" 'ValueError: traceback-smoke-invalid-value'
assert_contains "$output" 'standalone-error-smoke: database unavailable'
assert_contains "$output" 'adjacent-error-one-smoke: cache unavailable'
assert_contains "$output" 'adjacent-error-two-smoke: queue unavailable'
assert_contains "$output" 'early-time-filter-control-smoke: traceback-smoke-invalid-value'
assert_contains "$output" 'query-filter-control-smoke: unrelated failure'
assert_contains "$output" 'level-filter-control-smoke: traceback-smoke-invalid-value'
assert_contains "$output" 'time-filter-control-smoke: traceback-smoke-invalid-value'
for ordinary_token in \
    ordinary-info-before-smoke \
    ordinary-info-separator-smoke \
    ordinary-info-after-smoke; do
    if grep -Fq -- "$ordinary_token" "$output"; then
        printf '普通 INFO 日志被错误展示为错误事件：%s\n' "$ordinary_token" >&2
        cat "$output" >&2
        exit 1
    fi
done
if [[ $(grep -Fc -- "$log_file:7-13" "$output") -ne 1 ]]; then
    printf '预期第 7–13 行堆栈恰好展示为一个事件。完整输出：\n' >&2
    cat "$output" >&2
    exit 1
fi
assert_full_output "$output" "$log_file"

cat "$log_file" | "$logloom_bin" error-events - >"$stdin_output"
assert_contains "$stdin_output" '错误事件（8 条）：'
assert_contains "$stdin_output" 'stdin:2'
assert_contains "$stdin_output" 'stdin:3'
assert_contains "$stdin_output" 'stdin:4'
assert_contains "$stdin_output" 'stdin:6'
assert_contains "$stdin_output" 'stdin:7-13'
assert_contains "$stdin_output" 'ValueError: traceback-smoke-invalid-value'
assert_contains "$stdin_output" 'standalone-error-smoke: database unavailable'
assert_contains "$stdin_output" 'early-time-filter-control-smoke: traceback-smoke-invalid-value'
assert_contains "$stdin_output" 'query-filter-control-smoke: unrelated failure'
assert_contains "$stdin_output" 'level-filter-control-smoke: traceback-smoke-invalid-value'
assert_contains "$stdin_output" 'time-filter-control-smoke: traceback-smoke-invalid-value'
assert_full_output "$stdin_output" stdin

"$logloom_bin" error-events "$log_file" \
    --query traceback-smoke-invalid-value \
    --level ERROR \
    --from 2026-12-17T10:00:02Z \
    --to 2026-12-17T10:00:02Z >"$filtered_output"
assert_contains "$filtered_output" '错误事件（1 条）：'
assert_contains "$filtered_output" "$log_file:7-13"
assert_contains "$filtered_output" 'ValueError: traceback-smoke-invalid-value'
if grep -Eq -- 'standalone-error-smoke|adjacent-error-one-smoke|adjacent-error-two-smoke' "$filtered_output"; then
    printf '预期命令行筛选仅返回匹配的堆栈事件。完整输出：\n' >&2
    cat "$filtered_output" >&2
    exit 1
fi
if grep -Eq -- 'early-time-filter-control-smoke|query-filter-control-smoke|level-filter-control-smoke|time-filter-control-smoke' "$filtered_output"; then
    printf '预期关键词、级别及时间筛选排除对应的负控制事件。完整输出：\n' >&2
    cat "$filtered_output" >&2
    exit 1
fi
assert_exact_output "$filtered_output" <<EXPECTED
错误事件（1 条）：

$log_file:7-13 [ERROR] ValueError: traceback-smoke-invalid-value
2026-12-17T10:00:02Z ERROR traceback-header-smoke: request failed
Traceback (most recent call last):
  File "/srv/worker.py", line 17, in parse
    return int(value)
  File "/srv/worker.py", line 8, in load
    return payload.strip()
ValueError: traceback-smoke-invalid-value
EXPECTED

"$logloom_bin" error-events "$log_file" --query 'no-such-error-event-smoke-token' >"$empty_output"
if [[ ! -s $empty_output ]] || ! grep -Fq -- '没有找到符合条件的错误事件。' "$empty_output" || \
    grep -Fq -- 'standalone-error-smoke' "$empty_output" || \
    grep -Fq -- 'traceback-smoke-invalid-value' "$empty_output" || \
    grep -Fq -- 'adjacent-error-one-smoke' "$empty_output" || \
    grep -Fq -- 'adjacent-error-two-smoke' "$empty_output" || \
    grep -Fq -- 'early-time-filter-control-smoke' "$empty_output" || \
    grep -Fq -- 'query-filter-control-smoke' "$empty_output" || \
    grep -Fq -- 'level-filter-control-smoke' "$empty_output" || \
    grep -Fq -- 'time-filter-control-smoke' "$empty_output" || \
    grep -Fq -- "$log_file:2" "$empty_output" || grep -Fq -- "$log_file:7-13" "$empty_output"; then
    printf '预期无匹配的查询返回可读空结果。完整输出：\n' >&2
    cat "$empty_output" >&2
    exit 1
fi

printf '%s\n' '--- 输入日志（原始行号）---'
nl -ba "$log_file"
printf '%s\n' '--- 文件输入事件 ---'
cat "$output"
printf '%s\n' '--- 标准输入事件 ---'
cat "$stdin_output"
printf '%s\n' '--- 筛选事件（关键词、级别、起止时间）---'
cat "$filtered_output"
printf '%s\n' '--- 空结果 ---'
cat "$empty_output"
printf '%s\n' '错误事件冒烟测试通过：堆栈分组、相邻独立错误、普通 INFO 排除、命令行筛选、标准输入、完整原文及顺序缩进定位、可读空结果。'
