#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (( $# > 1 )); then
    printf 'Usage: %s [logloom-binary]\n' "${0##*/}" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-error-peaks.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT
tmp_dir=$(cd -- "$tmp_dir" && pwd -P)

if (( $# == 1 )); then
    logloom_bin=$1
else
    if ! command -v cargo >/dev/null 2>&1; then
        printf 'cargo is required to build Logloom for this smoke test.\n' >&2
        exit 1
    fi
    target_dir="$tmp_dir/cargo-target"
    cargo build --locked --manifest-path "$repo_root/Cargo.toml" \
        --target-dir "$target_dir" --bin logloom
    logloom_bin="$target_dir/debug/logloom"
fi

if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom binary is not executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

api_log="$tmp_dir/api.jsonl"
worker_log="$tmp_dir/worker.jsonl"
non_errors_log="$tmp_dir/non-errors.jsonl"
peaks_output="$tmp_dir/peaks.txt"
range_output="$tmp_dir/range.txt"
no_errors_output="$tmp_dir/no-errors.txt"
context_output="$tmp_dir/context.txt"
actual_rows="$tmp_dir/actual-rows.txt"
expected_rows="$tmp_dir/expected-rows.txt"

cat >"$api_log" <<'LOG'
{"timestamp":"2026-12-23T10:00:00Z","level":"INFO","message":"api context before"}
{"timestamp":"2026-12-23T10:00:10Z","level":"ERROR","message":"minute peak api first"}
{"timestamp":"2026-12-23T10:00:20Z","level":"INFO","message":"api context after"}
{"timestamp":"2026-12-23T10:02:10Z","level":"CRITICAL","message":"minute peak api second"}
{"timestamp":"2026-12-23T10:02:59.999Z","level":"ERROR","message":"minute peak at range end"}
{"timestamp":"2026-12-23T10:04:00Z","level":"ERROR","message":"outside requested range"}
{"timestamp":"not-a-time","level":"ERROR","message":"invalid timestamp error"}
{"level":"ERROR","message":"missing timestamp error"}
LOG

cat >"$worker_log" <<'LOG'
{"timestamp":"2026-12-23T10:00:40Z","level":"FATAL","message":"minute peak worker first"}
{"timestamp":"2026-12-23T10:02:20Z","level":"ERROR","message":"minute peak worker second"}
{"timestamp":"2026-12-23T10:03:00Z","level":"ERROR","message":"outside requested range worker"}
LOG

cat >"$non_errors_log" <<'LOG'
{"timestamp":"2026-12-23T10:00:00Z","level":"INFO","message":"service started"}
{"timestamp":"2026-12-23T10:01:00Z","level":"WARN","message":"service is busy"}
LOG

assert_line() {
    local file=$1
    local expected=$2
    if ! grep -Fqx -- "$expected" "$file"; then
        printf 'Expected output line was missing: %s\nOutput:\n' "$expected" >&2
        cat "$file" >&2
        exit 1
    fi
}

assert_peak_rows() {
    local output_file=$1
    shift
    awk 'index($0, " | ") && index($0, " 条 | 代表来源：") { print }' \
        "$output_file" >"$actual_rows"
    printf '%s\n' "$@" >"$expected_rows"
    if ! diff -u "$expected_rows" "$actual_rows"; then
        printf 'Peak bucket rows were incorrect. Full output:\n' >&2
        cat "$output_file" >&2
        exit 1
    fi
}

"$logloom_bin" peaks --granularity 1m "$api_log" "$worker_log" >"$peaks_output"
assert_line "$peaks_output" '错误记录总数：9'
assert_line "$peaks_output" '有效时间错误记录：7'
assert_line "$peaks_output" '无有效时间错误记录：2'
assert_peak_rows "$peaks_output" \
    "2026-12-23T10:02:00Z | 3 条 | 代表来源：$api_log:4" \
    "2026-12-23T10:00:00Z | 2 条 | 代表来源：$api_log:2" \
    "2026-12-23T10:03:00Z | 1 条 | 代表来源：$worker_log:3" \
    "2026-12-23T10:04:00Z | 1 条 | 代表来源：$api_log:6"

"$logloom_bin" peaks --granularity 1m \
    --from '2026-12-23T10:00:00Z' --to '2026-12-23T10:02' \
    "$api_log" "$worker_log" >"$range_output"
assert_line "$range_output" '错误记录总数：7'
assert_line "$range_output" '有效时间错误记录：5'
assert_line "$range_output" '无有效时间错误记录：2'
assert_peak_rows "$range_output" \
    "2026-12-23T10:02:00Z | 3 条 | 代表来源：$api_log:4" \
    "2026-12-23T10:00:00Z | 2 条 | 代表来源：$api_log:2"

"$logloom_bin" peaks --granularity 1m "$non_errors_log" >"$no_errors_output"
assert_line "$no_errors_output" '错误记录总数：0'
assert_line "$no_errors_output" '未发现 ERROR、FATAL 或 CRITICAL 记录。'

"$logloom_bin" context --file "$api_log" --line 2 --before 1 --after 1 \
    >"$context_output"
printf '%s\n' \
    "$api_log:1:   {\"timestamp\":\"2026-12-23T10:00:00Z\",\"level\":\"INFO\",\"message\":\"api context before\"}" \
    "$api_log:2: > {\"timestamp\":\"2026-12-23T10:00:10Z\",\"level\":\"ERROR\",\"message\":\"minute peak api first\"}" \
    "$api_log:3:   {\"timestamp\":\"2026-12-23T10:00:20Z\",\"level\":\"INFO\",\"message\":\"api context after\"}" \
    >"$expected_rows"
if ! diff -u "$expected_rows" "$context_output"; then
    printf 'Context output did not preserve the representative source line.\n' >&2
    exit 1
fi

printf 'Error peaks smoke test passed.\n'
