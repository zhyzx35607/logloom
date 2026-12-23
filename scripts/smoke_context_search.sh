#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (( $# > 1 )); then
    printf 'Usage: %s [logloom-binary]\n' "${0##*/}" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-context-search.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT
tmp_dir=$(cd -- "$tmp_dir" && pwd -P)

if [[ -n ${LOGLOOM_BIN:-} ]]; then
    logloom_bin=$LOGLOOM_BIN
elif (( $# == 1 )); then
    logloom_bin=$1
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
        if ! command -v cargo >/dev/null 2>&1; then
            printf 'No Logloom binary found. Set LOGLOOM_BIN, pass a binary path, or install cargo.\n' >&2
            exit 1
        fi
        build_target="$tmp_dir/cargo-target"
        cargo build --locked --manifest-path "$repo_root/Cargo.toml" \
            --target-dir "$build_target" --bin logloom
        logloom_bin="$build_target/debug/logloom"
    fi
fi

if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom binary is not executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

api_log="$repo_root/examples/context_search/api.log"
worker_log="$repo_root/examples/context_search/worker.log"
output="$tmp_dir/context-output.txt"
no_match_output="$tmp_dir/no-match-output.txt"
actual_rows="$tmp_dir/actual-rows.txt"
expected_rows="$tmp_dir/expected-rows.txt"

"$logloom_bin" "$api_log" "$worker_log" \
    --query CTX_MATCH --before-context 1 --after-context 1 >"$output"

if ! grep -Fq '关键词查询结果（5 条）：' "$output"; then
    printf 'Expected five CTX_MATCH rows. Full output:\n' >&2
    cat "$output" >&2
    exit 1
fi

awk -v api_prefix="$api_log:" -v worker_prefix="$worker_log:" '
    index($0, api_prefix) == 1 || index($0, worker_prefix) == 1 { print }
' "$output" >"$actual_rows"
{
    printf '%s\n' \
        "$api_log:1: > ERROR CTX_MATCH api head-hit" \
        "$api_log:2:   INFO api head-followup" \
        "$api_log:3:   INFO api adjacent-context-before" \
        "$api_log:4: > ERROR CTX_MATCH api adjacent-hit-a" \
        "$api_log:5: > ERROR CTX_MATCH api adjacent-hit-b" \
        "$api_log:6:   INFO api adjacent-context-after" \
        "$api_log:7:   INFO api tail-context-before" \
        "$api_log:8: > ERROR CTX_MATCH api tail-hit" \
        "$worker_log:1:   INFO worker file-start" \
        "$worker_log:2: > ERROR CTX_MATCH worker isolated-hit" \
        "$worker_log:3:   INFO worker after-isolated"
} >"$expected_rows"

if ! diff -u "$expected_rows" "$actual_rows"; then
    printf 'Context rows had incorrect content, source/line labels, markers, order, or de-duplication. Full output:\n' >&2
    cat "$output" >&2
    exit 1
fi

"$logloom_bin" "$api_log" "$worker_log" \
    --query CTX_NO_MATCH --before-context 1 --after-context 1 >"$no_match_output"
if ! grep -Fq '关键词查询结果（0 条）：' "$no_match_output"; then
    printf 'Expected a zero-match query result. Full output:\n' >&2
    cat "$no_match_output" >&2
    exit 1
fi
if awk -v api_prefix="$api_log:" -v worker_prefix="$worker_log:" '
    index($0, api_prefix) == 1 || index($0, worker_prefix) == 1 { found = 1 }
    END { exit(found ? 0 : 1) }
' "$no_match_output"; then
    printf 'A zero-match query unexpectedly emitted log rows. Full output:\n' >&2
    cat "$no_match_output" >&2
    exit 1
fi

printf 'Context search smoke test passed.\n'
