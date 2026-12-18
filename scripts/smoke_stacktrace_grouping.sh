#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (( $# > 1 )); then
    printf 'Usage: %s [logloom-binary]\n' "${0##*/}" >&2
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
        printf 'No Logloom binary found. Set LOGLOOM_BIN or build target/debug/logloom / target/release/logloom.\n' >&2
        exit 1
    fi
fi

if [[ $logloom_bin != /* ]]; then
    logloom_bin="$PWD/$logloom_bin"
fi
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom binary is not executable: %s\n' "$logloom_bin" >&2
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
        printf 'Expected output to contain %s. Complete output:\n' "$expected" >&2
        cat "$file" >&2
        exit 1
    fi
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
        printf 'Ordinary INFO log was incorrectly rendered as an error event: %s\n' "$ordinary_token" >&2
        cat "$output" >&2
        exit 1
    fi
done
if [[ $(grep -Fc -- "$log_file:7-13" "$output") -ne 1 ]]; then
    printf 'Expected exactly one rendered traceback event at lines 7–13. Complete output:\n' >&2
    cat "$output" >&2
    exit 1
fi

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

"$logloom_bin" error-events "$log_file" \
    --query traceback-smoke-invalid-value \
    --level ERROR \
    --from 2026-12-17T10:00:02Z \
    --to 2026-12-17T10:00:02Z >"$filtered_output"
assert_contains "$filtered_output" '错误事件（1 条）：'
assert_contains "$filtered_output" "$log_file:7-13"
assert_contains "$filtered_output" 'ValueError: traceback-smoke-invalid-value'
if grep -Eq -- 'standalone-error-smoke|adjacent-error-one-smoke|adjacent-error-two-smoke' "$filtered_output"; then
    printf 'Expected CLI filters to return only the matching traceback event. Complete output:\n' >&2
    cat "$filtered_output" >&2
    exit 1
fi
if grep -Eq -- 'early-time-filter-control-smoke|query-filter-control-smoke|level-filter-control-smoke|time-filter-control-smoke' "$filtered_output"; then
    printf 'Expected query, level, and time filters to exclude their control events. Complete output:\n' >&2
    cat "$filtered_output" >&2
    exit 1
fi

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
    printf 'Expected a readable empty result for a non-matching query. Complete output:\n' >&2
    cat "$empty_output" >&2
    exit 1
fi

printf '%s\n' '--- input log (original line numbers) ---'
nl -ba "$log_file"
printf '%s\n' '--- file input events ---'
cat "$output"
printf '%s\n' '--- stdin events ---'
cat "$stdin_output"
printf '%s\n' '--- filtered events (query, level, from, to) ---'
cat "$filtered_output"
printf '%s\n' '--- empty result ---'
cat "$empty_output"
printf '%s\n' 'Error events smoke test passed: grouped traceback, adjacent standalone errors, ordinary INFO exclusion, CLI filters, stdin, original line numbers, and readable empty result.'
