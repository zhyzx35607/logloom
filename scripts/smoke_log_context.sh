#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if [[ -n ${LOGLOOM_BIN:-} ]]; then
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

if [[ ! -x $logloom_bin ]]; then
    printf 'LOGLOOM_BIN is not executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-context.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

api_log="$tmp_dir/api.log"
worker_log="$tmp_dir/worker.log"
actual_rows="$tmp_dir/actual-rows.txt"
expected_rows="$tmp_dir/expected-rows.txt"
output="$tmp_dir/filter-output.txt"

cat >"$api_log" <<'LOG'
ERROR api first-hit
INFO api after-first
INFO api before-middle
ERROR api middle-hit
INFO api after-middle
INFO api before-last
ERROR api last-hit
LOG

cat >"$worker_log" <<'LOG'
INFO worker before-file-boundary
INFO worker before-hit
ERROR worker hit
INFO worker after-hit
LOG

"$logloom_bin" "$api_log" "$worker_log" --level ERROR \
    --context-before 1 --context-after 1 >"$output"

if "$logloom_bin" "$api_log" --context-before 1 >"$tmp_dir/unfiltered-output.txt" 2>&1; then
    printf 'Expected context without a filter to be rejected. Output was:\n' >&2
    cat "$tmp_dir/unfiltered-output.txt" >&2
    exit 1
fi
if ! grep -Fq '上下文选项需要搭配 --level、--from 或 --to 筛选条件' "$tmp_dir/unfiltered-output.txt"; then
    printf 'Expected a clear context/filter validation error. Output was:\n' >&2
    cat "$tmp_dir/unfiltered-output.txt" >&2
    exit 1
fi

if ! grep -Fq '日志筛选结果（4 条）：' "$output"; then
    printf 'Expected the filter to report four ERROR matches. Output was:\n' >&2
    cat "$output" >&2
    exit 1
fi

awk -v api_prefix="$api_log:" -v worker_prefix="$worker_log:" \
    'index($0, api_prefix) == 1 || index($0, worker_prefix) == 1 { print }' \
    "$output" >"$actual_rows"

{
    printf '%s\n' \
        "$api_log:1: > ERROR api first-hit" \
        "$api_log:2:   INFO api after-first" \
        "$api_log:3:   INFO api before-middle" \
        "$api_log:4: > ERROR api middle-hit" \
        "$api_log:5:   INFO api after-middle" \
        "$api_log:6:   INFO api before-last" \
        "$api_log:7: > ERROR api last-hit" \
        "$worker_log:2:   INFO worker before-hit" \
        "$worker_log:3: > ERROR worker hit" \
        "$worker_log:4:   INFO worker after-hit"
} >"$expected_rows"

if ! diff -u "$expected_rows" "$actual_rows"; then
    printf 'Filtered context rows had incorrect content, source/line labels, or order. Full output:\n' >&2
    cat "$output" >&2
    exit 1
fi

printf 'Filtered log context smoke test passed.\n'
