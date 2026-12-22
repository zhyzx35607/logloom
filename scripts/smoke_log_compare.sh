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
        if ! command -v cargo >/dev/null 2>&1; then
            printf 'cargo is required to build Logloom for this smoke test.\n' >&2
            exit 1
        fi
        (
            cd -- "$repo_root"
            cargo build --locked --bin logloom
        )
        logloom_bin="$target_dir/debug/logloom"
    fi
fi

if [[ $logloom_bin != /* ]]; then
    logloom_bin="$PWD/$logloom_bin"
fi
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom binary is not executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

before_file="$repo_root/examples/log_compare/before.log"
after_file="$repo_root/examples/log_compare/after.log"
tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-log-compare.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT
output="$tmp_dir/compare-output.txt"

NO_COLOR=1 "$logloom_bin" compare "$before_file" "$after_file" --level error >"$output"

if ! grep -Fq '日志级别对比：ERROR；' "$output"; then
    printf 'Expected the comparison to report the ERROR level. Output was:\n' >&2
    cat "$output" >&2
    exit 1
fi

if ! grep -Eq '^错误组变化：新增 [1-9][0-9]*，消失 [1-9][0-9]*，持续 [1-9][0-9]*（次数增多 [0-9]+，次数减少 [0-9]+，未变化 [1-9][0-9]*）$' "$output"; then
    printf 'Expected added, removed, and persistent ERROR groups in the comparison summary. Output was:\n' >&2
    cat "$output" >&2
    exit 1
fi

for section in '新增错误组' '消失错误组' '持续错误组'; do
    if ! grep -Fq "$section" "$output"; then
        printf 'Expected the comparison output to include the %s section. Output was:\n' "$section" >&2
        cat "$output" >&2
        exit 1
    fi
done

if grep -Eq '\[(INFO|WARN)\]' "$output"; then
    printf 'Expected --level error to exclude non-ERROR groups. Output was:\n' >&2
    cat "$output" >&2
    exit 1
fi

printf 'Log comparison smoke test passed.\n'
