#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (( $# > 1 )); then
    printf 'Usage: %s [logloom-binary]\n' "${0##*/}" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-error-context-view.XXXXXX")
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
    cargo build --manifest-path "$repo_root/Cargo.toml" --target-dir "$target_dir" --bin logloom
    logloom_bin="$target_dir/debug/logloom"
fi

if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom build did not produce an executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

log_file="$tmp_dir/service.jsonl"
output="$tmp_dir/error-context.txt"
no_match_output="$tmp_dir/no-match.txt"
actual_rows="$tmp_dir/actual-rows.txt"
expected_rows="$tmp_dir/expected-rows.txt"
error_match='database connection pool exhausted'

cat >"$log_file" <<'LOG'
{"timestamp":"2026-12-17T10:00:00Z","level":"INFO","service":"api","message":"service started"}
{"timestamp":"2026-12-17T10:00:01Z","level":"INFO","service":"api","request_id":"req-42","message":"request accepted"}
{"timestamp":"2026-12-17T10:00:02Z","level":"WARN","service":"database","message":"connection pool near capacity"}
{"timestamp":"2026-12-17T10:00:03Z","level":"ERROR","service":"database","request_id":"req-42","message":"database connection pool exhausted"}
{"timestamp":"2026-12-17T10:00:04Z","level":"INFO","service":"database","message":"retry scheduled"}
{"timestamp":"2026-12-17T10:00:05Z","level":"INFO","service":"api","request_id":"req-42","message":"request completed"}
LOG

"$logloom_bin" error-context "$log_file" --query "$error_match" \
    --before 2 --after 1 >"$output"

awk -v prefix="$log_file:" '
    index($0, prefix) == 1 {
        row = substr($0, length(prefix) + 1)
        if (row ~ /^[0-9]+: /) print
    }
' "$output" >"$actual_rows"
{
    printf '%s\n' \
        "$log_file:2:   {\"timestamp\":\"2026-12-17T10:00:01Z\",\"level\":\"INFO\",\"service\":\"api\",\"request_id\":\"req-42\",\"message\":\"request accepted\"}" \
        "$log_file:3:   {\"timestamp\":\"2026-12-17T10:00:02Z\",\"level\":\"WARN\",\"service\":\"database\",\"message\":\"connection pool near capacity\"}" \
        "$log_file:4: > {\"timestamp\":\"2026-12-17T10:00:03Z\",\"level\":\"ERROR\",\"service\":\"database\",\"request_id\":\"req-42\",\"message\":\"database connection pool exhausted\"}" \
        "$log_file:5:   {\"timestamp\":\"2026-12-17T10:00:04Z\",\"level\":\"INFO\",\"service\":\"database\",\"message\":\"retry scheduled\"}"
} >"$expected_rows"

if ! diff -u "$expected_rows" "$actual_rows"; then
    printf 'Error context rows had incorrect matches, bounds, or source line numbers. Full output:\n' >&2
    cat "$output" >&2
    exit 1
fi
if ! grep -Fq "$error_match" "$output"; then
    printf 'Expected the matching error to appear in the context output. Full output:\n' >&2
    cat "$output" >&2
    exit 1
fi

"$logloom_bin" error-context "$log_file" --query 'missing service connection' \
    --before 1 --after 1 >"$no_match_output"
if ! grep -Fq '没有找到符合条件的 ERROR、FATAL 或 CRITICAL 日志。' "$no_match_output"; then
    printf 'Expected a Simplified Chinese no-match message. Output was:\n' >&2
    cat "$no_match_output" >&2
    exit 1
fi

printf 'Error context view smoke test passed.\n'
