#!/bin/sh
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo_root=$(CDPATH= cd -- "$script_dir/.." && pwd)

if [ "$#" -gt 1 ]; then
    printf '用法：%s [LOGLOOM_BINARY]\n' "$0" >&2
    exit 2
fi

logloom_bin=
if [ "$#" -eq 1 ]; then
    logloom_bin=$1
elif [ -n "${LOGLOOM_BIN:-}" ]; then
    logloom_bin=$LOGLOOM_BIN
else
    target_dir=${CARGO_TARGET_DIR:-target}
    case $target_dir in
        /*) ;;
        *) target_dir="$repo_root/$target_dir" ;;
    esac
    if [ -x "$target_dir/debug/logloom" ]; then
        logloom_bin="$target_dir/debug/logloom"
    elif [ -x "$target_dir/release/logloom" ]; then
        logloom_bin="$target_dir/release/logloom"
    fi
fi

if [ -n "$logloom_bin" ]; then
    case $logloom_bin in
        /*) ;;
        *) logloom_bin="$PWD/$logloom_bin" ;;
    esac
    if [ ! -x "$logloom_bin" ]; then
        printf 'Logloom 二进制不可执行：%s\n' "$logloom_bin" >&2
        exit 1
    fi
elif ! command -v cargo >/dev/null 2>&1; then
    printf '找不到可用的 Logloom 二进制，且 cargo 不可用。\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-json-field-filter.XXXXXX")
trap 'rm -rf "$tmp_dir"' EXIT HUP INT TERM

input="$tmp_dir/events.jsonl"
invalid_input="$tmp_dir/invalid.jsonl"
matched_output="$tmp_dir/matched.txt"
missing_field_output="$tmp_dir/missing-field.txt"
no_match_output="$tmp_dir/no-match.txt"
invalid_json_output="$tmp_dir/invalid-json.txt"

cat >"$input" <<'JSONL'
{"timestamp":"2026-12-17T10:00:00Z","context":{"service":"api"},"message":"nested field match"}
{"timestamp":"2026-12-17T10:00:01Z","context":{"service":"worker"},"message":"different nested value"}
{"timestamp":"2026-12-17T10:00:02Z","context":{"component":"scheduler"},"message":"field is absent"}
JSONL
printf '%s\n' '{"context":{"service":"api"},"message":' >"$invalid_input"

fail() {
    printf 'JSON 字段筛选冒烟验证失败：%s\n' "$1" >&2
    if [ -f "${2:-}" ]; then
        cat "$2" >&2
    fi
    exit 1
}

run_filter() {
    output_file=$1
    log_file=$2
    field=$3
    value=$4

    if [ -n "$logloom_bin" ]; then
        if ! "$logloom_bin" json-filter "$log_file" --field "$field" --value "$value" >"$output_file" 2>&1; then
            fail "json-filter 命令执行失败：字段 $field" "$output_file"
        fi
    else
        if ! cargo run --quiet --manifest-path "$repo_root/Cargo.toml" --bin logloom -- json-filter "$log_file" --field "$field" --value "$value" >"$output_file" 2>&1; then
            fail "json-filter 命令执行失败：字段 $field" "$output_file"
        fi
    fi
}

require_contains() {
    output_file=$1
    expected=$2
    description=$3

    if ! grep -F -q -- "$expected" "$output_file"; then
        fail "$description（缺少“$expected”）" "$output_file"
    fi
}

run_filter "$matched_output" "$input" context.service api
matched_line=$(sed -n '1p' "$input")
if ! grep -F -x -q -- "$input:1: $matched_line" "$matched_output"; then
    fail '字段匹配结果未保留原始路径、行号和 JSON 内容' "$matched_output"
fi
if grep -F -q -- "$input:2:" "$matched_output" || grep -F -q -- "$input:3:" "$matched_output"; then
    fail '字段筛选包含了不匹配或缺少字段的记录' "$matched_output"
fi

run_filter "$missing_field_output" "$input" context.region us-west
require_contains "$missing_field_output" 'context.region' '缺失字段提示没有标明字段名'
if ! grep -E -q '不存在|缺失|未找到|没有|不含|missing|not found' "$missing_field_output"; then
    fail '缺失字段提示没有说明字段不存在' "$missing_field_output"
fi

run_filter "$no_match_output" "$input" context.service no-such-service
require_contains "$no_match_output" 'no-such-service' '无匹配提示没有标明目标值'
if ! grep -E -q '没有.*匹配|未找到.*匹配|无匹配|没有找到符合|0 条|no match|no results' "$no_match_output"; then
    fail '无匹配提示没有说明找不到符合记录' "$no_match_output"
fi

run_filter "$invalid_json_output" "$invalid_input" context.service api
require_contains "$invalid_json_output" "$invalid_input:1" '格式错误提示没有标明来源行号'
if ! grep -E -i -q 'JSON.*(解析|格式|无效|invalid|malformed)|(解析|格式|无效).*JSON' "$invalid_json_output"; then
    fail '格式错误提示没有说明 JSON 无效' "$invalid_json_output"
fi

printf 'JSON 字段筛选冒烟验证通过。\n'
