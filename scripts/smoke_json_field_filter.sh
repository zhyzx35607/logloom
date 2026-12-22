#!/bin/sh
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
input="$repo_root/examples/json_field_filter/events.jsonl"
expected="$repo_root/examples/json_field_filter/matched-payments.jsonl"

if [ -n "${LOGLOOM_BIN:-}" ]; then
    logloom_bin=$LOGLOOM_BIN
elif [ -n "${1:-}" ]; then
    logloom_bin=$1
else
    target_dir=${CARGO_TARGET_DIR:-$repo_root/target}
    case $target_dir in
        /*) ;;
        *)
        target_dir="$repo_root/$target_dir"
            ;;
    esac
    if [ -x "$target_dir/debug/logloom" ]; then
        logloom_bin="$target_dir/debug/logloom"
    elif [ -x "$target_dir/release/logloom" ]; then
        logloom_bin="$target_dir/release/logloom"
    else
        (cd "$repo_root" && cargo build --quiet --bin logloom)
        logloom_bin="$target_dir/debug/logloom"
    fi
fi
case $logloom_bin in
    /*) ;;
    *)
    logloom_bin="$PWD/$logloom_bin"
        ;;
esac
if [ ! -x "$logloom_bin" ]; then
    printf 'Logloom 二进制不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-json-field-filter.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' 0 HUP INT TERM
matched_output="$tmp_dir/matched.jsonl"
no_match_output="$tmp_dir/no-match.jsonl"
matched_log="$tmp_dir/matched.log"
no_match_log="$tmp_dir/no-match.log"
overwrite_log="$tmp_dir/overwrite.log"
input_before="$tmp_dir/events-before.jsonl"

cp "$input" "$input_before"

if ! "$logloom_bin" json-filter "$input" --field context.service --value payments --output "$matched_output" >"$matched_log" 2>&1; then
    printf 'JSON 字段筛选命令失败：\n' >&2
    cat "$matched_log" >&2
    exit 1
fi
if ! cmp -s "$expected" "$matched_output"; then
    printf '导出内容与预期不一致。实际结果：\n' >&2
    cat "$matched_output" >&2
    exit 1
fi
if ! grep -F -q -- "$input:1:" "$matched_log" || ! grep -F -q -- "$input:3:" "$matched_log"; then
    printf '终端结果缺少匹配记录的来源或行号：\n' >&2
    cat "$matched_log" >&2
    exit 1
fi
if grep -F -q -- "$input:2:" "$matched_log"; then
    printf '终端结果错误地包含非匹配记录：\n' >&2
    cat "$matched_log" >&2
    exit 1
fi
if ! grep -F -q -- "JSON 格式错误：$input:4:" "$matched_log"; then
    printf '格式错误行缺少可识别的来源和行号：\n' >&2
    cat "$matched_log" >&2
    exit 1
fi

if ! "$logloom_bin" json-filter "$input" --field context.service --value missing-service --output "$no_match_output" >"$no_match_log" 2>&1; then
    printf '无匹配筛选命令失败：\n' >&2
    cat "$no_match_log" >&2
    exit 1
fi
if [ -s "$no_match_output" ]; then
    printf '无匹配结果的导出文件应为空：\n' >&2
    cat "$no_match_output" >&2
    exit 1
fi
if ! grep -F -q -- '没有找到匹配记录' "$no_match_log"; then
    printf '无匹配提示未显示：\n' >&2
    cat "$no_match_log" >&2
    exit 1
fi

if "$logloom_bin" json-filter "$input" --field context.service --value payments --output "$input" >"$overwrite_log" 2>&1; then
    printf '命令不应允许导出文件覆盖输入日志：\n' >&2
    cat "$overwrite_log" >&2
    exit 1
fi
if ! cmp -s "$input_before" "$input" || ! grep -F -q -- '不能覆盖输入日志' "$overwrite_log"; then
    printf '输入日志覆盖保护失败：\n' >&2
    cat "$overwrite_log" >&2
    exit 1
fi

printf 'JSON 字段筛选冒烟验证通过。\n'
