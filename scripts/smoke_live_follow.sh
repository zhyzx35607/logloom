#!/usr/bin/env bash
set -euo pipefail

repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
if (($# > 1)); then
    printf '用法：%s [LOGLOOM_BINARY]\n' "${BASH_SOURCE[0]}" >&2
    exit 2
fi

logloom_bin=${1:-${LOGLOOM_BIN:-}}
if [[ -z $logloom_bin ]]; then
    target_dir=${CARGO_TARGET_DIR:-target}
    if [[ $target_dir != /* ]]; then
        target_dir="$repo_root/$target_dir"
    fi
    if [[ -x "$target_dir/debug/logloom" ]]; then
        logloom_bin="$target_dir/debug/logloom"
    else
        logloom_bin="$target_dir/release/logloom"
    fi
fi
if [[ $logloom_bin != /* ]]; then
    logloom_bin="$PWD/$logloom_bin"
fi
if [[ ! -f $logloom_bin || ! -x $logloom_bin ]]; then
    printf '找不到可执行的 logloom。请先构建或提供二进制路径：%s\n' "$logloom_bin" >&2
    exit 1
fi

tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/logloom-live-follow.XXXXXX")
sample="$repo_root/examples/live_follow/app.log"
log_file="$tmp_dir/app.log"
output_file="$tmp_dir/follow.out"
expected_file="$tmp_dir/expected.log"
follow_pid=

cleanup() {
    if [[ -n $follow_pid ]]; then
        kill -KILL "$follow_pid" 2>/dev/null || true
        wait "$follow_pid" 2>/dev/null || true
    fi
    rm -rf -- "$tmp_dir"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fail() {
    printf '实时跟随冒烟验证失败：%s\n' "$1" >&2
    cat -- "$output_file" >&2
    exit 1
}

wait_for_output() {
    local expected=$1
    local deadline=$((SECONDS + 10))
    while ((SECONDS < deadline)); do
        grep -Fq -- "$expected" "$output_file" && return 0
        kill -0 "$follow_pid" 2>/dev/null || fail '跟随进程提前退出'
        sleep 0.05
    done
    fail "等待输出超时：$expected"
}

other_level='2026-12-22T09:00:03Z WARN inventory timeout retry pending'
other_query='2026-12-22T09:00:04Z ERROR inventory response was malformed'
partial='2026-12-22T09:00:05Z ERROR inventory timeout'
suffix=' during live follow'
cp -- "$sample" "$log_file"
{
    cat -- "$sample"
    printf '%s\n' "$other_level" "$other_query" "$partial$suffix"
} >"$expected_file"

follow_command=("$logloom_bin" follow "$log_file" --query timeout --level ERROR --color always)
printf '$'
printf ' %q' "${follow_command[@]}"
printf '\n'
"${follow_command[@]}" >"$output_file" 2>&1 &
follow_pid=$!
wait_for_output '实时跟随已启动'

printf '%s\n%s\n%s' "$other_level" "$other_query" "$partial" >>"$log_file"
sleep 0.5
if grep -Fq -- "$log_file:" "$output_file"; then
    fail '换行前出现了历史日志、未完成行或过滤未命中的行'
fi

printf '%s\n' "$suffix" >>"$log_file"
expected_output="$log_file:6: "$'\e[31m'"$partial$suffix"$'\e[0m'
wait_for_output "$expected_output"

kill -INT "$follow_pid" || fail '无法向跟随进程发送 SIGINT'
deadline=$((SECONDS + 5))
while kill -0 "$follow_pid" 2>/dev/null; do
    ((SECONDS < deadline)) || fail '跟随进程收到 SIGINT 后超时'
    sleep 0.05
done
follow_status=0
wait "$follow_pid" || follow_status=$?
follow_pid=
if ((follow_status != 0)); then
    fail "跟随进程收到 SIGINT 后退出状态为 $follow_status"
fi
grep -Fq -- '实时跟随已停止。日志文件未被修改。' "$output_file" || fail '缺少正常停止提示'
if [[ $(grep -F -- "$log_file:" "$output_file") != "$expected_output" ]]; then
    fail '输出与预期的唯一高亮日志行不一致'
fi
cmp -s -- "$expected_file" "$log_file" || fail '跟随进程修改了日志文件'

cat -- "$output_file"
printf '实时跟随冒烟验证通过。\n'
