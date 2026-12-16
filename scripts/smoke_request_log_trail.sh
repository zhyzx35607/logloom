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
    if [[ -x "$target_dir/release/logloom" ]]; then
        logloom_bin="$target_dir/release/logloom"
    elif [[ -x "$target_dir/debug/logloom" ]]; then
        logloom_bin="$target_dir/debug/logloom"
    else
        printf '找不到 logloom 二进制文件，请先构建或设置 LOGLOOM_BIN。\n' >&2
        exit 1
    fi
fi

if [[ ! -x $logloom_bin ]]; then
    printf 'LOGLOOM_BIN 不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi

python3 "$repo_root/tests/request_log_trail_browser.py" \
    --binary "$logloom_bin" \
    --screenshot-dir "$repo_root/examples/request_log_trail/screenshots"
