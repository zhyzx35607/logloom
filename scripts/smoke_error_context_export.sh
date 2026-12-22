#!/bin/sh
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if [ "$#" -gt 1 ]; then
    printf 'Usage: %s [logloom-binary]\n' "${0##*/}" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-error-context-export.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT
tmp_dir=$(cd -- "$tmp_dir" && pwd -P)

if [ "$#" -eq 1 ]; then
    logloom_bin=$1
elif [ -n "${LOGLOOM_BIN:-}" ]; then
    logloom_bin=$LOGLOOM_BIN
else
    if ! command -v cargo >/dev/null 2>&1; then
        printf 'cargo is required to build Logloom for this smoke test.\n' >&2
        exit 1
    fi
    target_dir="$tmp_dir/cargo-target"
    cargo build --manifest-path "$repo_root/Cargo.toml" --target-dir "$target_dir" --bin logloom
    logloom_bin="$target_dir/debug/logloom"
fi

case $logloom_bin in
    /*) ;;
    *) logloom_bin="$PWD/$logloom_bin" ;;
esac
if [ ! -x "$logloom_bin" ]; then
    printf 'Logloom binary is not executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

log_file="$tmp_dir/service.jsonl"
output_file="$tmp_dir/error-context.txt"
stdout_file="$tmp_dir/error-context.stdout"
default_stdout_file="$tmp_dir/error-context.default.stdout"
actual_export_rows="$tmp_dir/actual-export-rows.txt"
actual_default_rows="$tmp_dir/actual-default-rows.txt"
expected_rows="$tmp_dir/expected-rows.txt"
error_match='database connection pool exhausted'

cat >"$log_file" <<'LOG'
{"timestamp":"2026-12-22T08:00:00Z","level":"INFO","service":"api","message":"service started"}
{"timestamp":"2026-12-22T08:00:01Z","level":"INFO","service":"api","request_id":"req-42","message":"request accepted"}
{"timestamp":"2026-12-22T08:00:02Z","level":"WARN","service":"database","message":"connection pool near capacity"}
{"timestamp":"2026-12-22T08:00:03Z","level":"ERROR","service":"database","request_id":"req-42","message":"database connection pool exhausted"}
{"timestamp":"2026-12-22T08:00:04Z","level":"INFO","service":"database","message":"retry scheduled"}
{"timestamp":"2026-12-22T08:00:05Z","level":"ERROR","service":"auth","message":"authentication failed"}
LOG

{
    "$logloom_bin" error-context "$log_file" --query "$error_match" \
        --before 2 --after 1 --output "$output_file"
} >"$stdout_file"

# Run without --output as well so the existing stdout rendering remains covered.
"$logloom_bin" error-context "$log_file" --query "$error_match" \
    --before 2 --after 1 >"$default_stdout_file"

if [ ! -s "$output_file" ]; then
    printf 'error-context did not generate a non-empty output file: %s\n' "$output_file" >&2
    exit 1
fi

awk -v prefix="$log_file:" '
    index($0, prefix) == 1 {
        row = substr($0, length(prefix) + 1)
        if (row ~ /^[0-9]+: /) print
    }
' "$output_file" >"$actual_export_rows"

awk -v prefix="$log_file:" '
    index($0, prefix) == 1 {
        row = substr($0, length(prefix) + 1)
        if (row ~ /^[0-9]+: /) print
    }
' "$default_stdout_file" >"$actual_default_rows"

{
    printf '%s\n' \
        "$log_file:2:   {\"timestamp\":\"2026-12-22T08:00:01Z\",\"level\":\"INFO\",\"service\":\"api\",\"request_id\":\"req-42\",\"message\":\"request accepted\"}" \
        "$log_file:3:   {\"timestamp\":\"2026-12-22T08:00:02Z\",\"level\":\"WARN\",\"service\":\"database\",\"message\":\"connection pool near capacity\"}" \
        "$log_file:4: > {\"timestamp\":\"2026-12-22T08:00:03Z\",\"level\":\"ERROR\",\"service\":\"database\",\"request_id\":\"req-42\",\"message\":\"database connection pool exhausted\"}" \
        "$log_file:5:   {\"timestamp\":\"2026-12-22T08:00:04Z\",\"level\":\"INFO\",\"service\":\"database\",\"message\":\"retry scheduled\"}"
} >"$expected_rows"

if ! diff -u "$expected_rows" "$actual_export_rows"; then
    printf 'Exported error context rows had incorrect filtering, bounds, markers, source paths, line numbers, or raw content. Full output:\n' >&2
    cat "$output_file" >&2
    exit 1
fi
if ! diff -u "$expected_rows" "$actual_default_rows"; then
    printf 'Default error-context stdout changed unexpectedly. Full output:\n' >&2
    cat "$default_stdout_file" >&2
    exit 1
fi
if ! grep -Fq '错误上下文（1 条命中）：' "$default_stdout_file"; then
    printf 'Expected the matching-error count in default stdout. Output was:\n' >&2
    cat "$default_stdout_file" >&2
    exit 1
fi
if grep -Fq 'authentication failed' "$output_file" || grep -Fq 'authentication failed' "$default_stdout_file"; then
    printf 'A non-matching ERROR record leaked into the exported or default context.\n' >&2
    exit 1
fi
if ! grep -Fq "$error_match" "$output_file"; then
    printf 'Expected the matching error to appear in the exported context.\n' >&2
    exit 1
fi

printf 'Error context export smoke test passed.\n'
