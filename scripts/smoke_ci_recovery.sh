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

fixture="$repo_root/tests/fixtures/release-failure.jsonl"
if [[ ! -f $fixture ]]; then
    printf 'Logloom recovery fixture is missing: %s\n' "$fixture" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
output_file=$(mktemp "${tmp_parent%/}/logloom-ci-recovery.XXXXXX.log")

set +e
"$logloom_bin" --level ERROR "$fixture" >"$output_file" 2>&1
status=$?
set -e

if (( status != 0 )); then
    printf 'Logloom recovery query failed with exit code %d. Complete output: %s\n' "$status" "$output_file" >&2
    cat "$output_file" >&2
    exit "$status"
fi

assert_output_contains() {
    local expected=$1
    if ! grep -Fq -- "$expected" "$output_file"; then
        printf 'Expected query output to contain %s. Complete output: %s\n' "$expected" "$output_file" >&2
        cat "$output_file" >&2
        exit 1
    fi
}

assert_output_contains '日志筛选结果（1 条）：'
assert_output_contains "$fixture:6:"
assert_output_contains '数据库连接池耗尽，等待连接超时 30 秒'

printf 'CI recovery smoke test passed. Complete output: %s\n' "$output_file"
