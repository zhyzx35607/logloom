#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (( $# > 1 )); then
    printf '用法：%s [logloom 二进制文件]\n' "$0" >&2
    exit 2
fi

target_dir=${CARGO_TARGET_DIR:-target}
if [[ $target_dir != /* ]]; then
    target_dir="$repo_root/$target_dir"
fi

if (( $# == 1 )); then
    logloom_bin=$1
elif [[ -n ${LOGLOOM_BIN:-} ]]; then
    logloom_bin=$LOGLOOM_BIN
else
    logloom_bin="$target_dir/release/logloom"
    if [[ ! -x $logloom_bin ]]; then
        if ! command -v cargo >/dev/null 2>&1; then
            printf '未找到 Cargo，无法构建 release 版 Logloom。\n' >&2
            exit 1
        fi
        printf '未找到 release 二进制文件，正在离线构建 Logloom。\n'
        if ! (cd -- "$repo_root" && CARGO_TARGET_DIR="$target_dir" CARGO_NET_OFFLINE=true cargo build --offline --release --bin logloom); then
            printf '离线构建失败；请准备 Cargo 依赖后重试。\n' >&2
            exit 1
        fi
    fi
fi

case $logloom_bin in
    /*) ;;
    *) logloom_bin="$PWD/$logloom_bin" ;;
esac
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom 二进制文件不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf '此冒烟验证需要 python3。\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-filter-report.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

api_log="$tmp_dir/api.jsonl"
worker_log="$tmp_dir/worker.jsonl"
empty_log="$tmp_dir/empty.jsonl"

cat >"$api_log" <<'LOG'
{"timestamp":"2026-12-18T09:59:59Z","level":"ERROR","service":"api","message":"DatabaseError: connection pool exhausted request_id=outside-before","password":"smoke-password-secret","api_key":"smoke-api-key-secret"}
{"timestamp":"2026-12-18T10:00:00Z","level":"ERROR","service":"api","message":"DatabaseError: connection pool exhausted request_id=api-start","password":"smoke-password-secret","api_key":"smoke-api-key-secret"}
{"timestamp":"2026-12-18T10:00:05Z","level":"INFO","service":"api","message":"health check passed"}
{"timestamp":"2026-12-18T10:00:10Z","level":"FATAL","service":"api","message":"GatewayError: upstream unavailable request_id=api-end","password":"smoke-password-secret","api_key":"smoke-api-key-secret"}
{"timestamp":"2026-12-18T10:00:11Z","level":"ERROR","service":"api","message":"DatabaseError: connection pool exhausted request_id=outside-after"}
LOG

cat >"$worker_log" <<'LOG'
{"timestamp":"2026-12-18T09:59:59Z","level":"ERROR","service":"worker","message":"DatabaseError: connection pool exhausted request_id=worker-before"}
{"timestamp":"2026-12-18T10:00:05Z","level":"ERROR","service":"worker","message":"DatabaseError: connection pool exhausted request_id=worker-mid","password":"smoke-password-secret","api_key":"smoke-api-key-secret"}
{"timestamp":"2026-12-18T10:00:10Z","level":"FATAL","service":"worker","message":"GatewayError: upstream unavailable request_id=worker-end","password":"smoke-password-secret","api_key":"smoke-api-key-secret"}
{"timestamp":"2026-12-18T10:00:11Z","level":"ERROR","service":"worker","message":"DatabaseError: connection pool exhausted request_id=worker-after"}
LOG

cp -- "$api_log" "$tmp_dir/api.original"
cp -- "$worker_log" "$tmp_dir/worker.original"
: >"$empty_log"

run_report() {
    local label=$1
    local stdout_path="$tmp_dir/$label.stdout"
    local stderr_path="$tmp_dir/$label.stderr"
    shift
    if ! "$logloom_bin" error-summary "$@" >"$stdout_path" 2>"$stderr_path"; then
        printf '错误摘要命令失败（%s）：\n' "$label" >&2
        cat -- "$stdout_path" "$stderr_path" >&2
        exit 1
    fi
}

from_time=2026-12-18T10:00:00Z
to_time=2026-12-18T10:00:10Z
all_json="$tmp_dir/all.json"
level_json="$tmp_dir/error-level.json"
service_json="$tmp_dir/api-service.json"
filtered_json="$tmp_dir/api-error-window.json"
filtered_html="$tmp_dir/api-error-window.html"
empty_json="$tmp_dir/empty.json"
no_match_json="$tmp_dir/no-match.json"
no_match_html="$tmp_dir/no-match.html"

run_report all "$api_log" "$worker_log" --format json --share --from "$from_time" --to "$to_time" --output "$all_json"
run_report level "$api_log" "$worker_log" --format json --share --level ERROR --from "$from_time" --to "$to_time" --output "$level_json"
run_report service "$api_log" "$worker_log" --format json --share --service api --from "$from_time" --to "$to_time" --output "$service_json"
run_report filtered-json "$api_log" "$worker_log" --format json --share --service api --level ERROR --from "$from_time" --to "$to_time" --output "$filtered_json"
run_report filtered-html "$api_log" "$worker_log" --format html --service api --level ERROR --from "$from_time" --to "$to_time" --output "$filtered_html"
run_report empty "$empty_log" --format json --share --output "$empty_json"
run_report no-match-json "$api_log" "$worker_log" --format json --share --service missing --from "$from_time" --to "$to_time" --output "$no_match_json"
run_report no-match-html "$api_log" "$worker_log" --format html --service missing --from "$from_time" --to "$to_time" --output "$no_match_html"

if ! cmp -s -- "$api_log" "$tmp_dir/api.original" || ! cmp -s -- "$worker_log" "$tmp_dir/worker.original"; then
    printf '错误摘要命令修改了原始日志文件。\n' >&2
    exit 1
fi

python3 - "$all_json" "$level_json" "$service_json" "$filtered_json" "$filtered_html" "$empty_json" "$no_match_json" "$no_match_html" <<'PY'
import json
import pathlib
import sys

(
    all_path,
    level_path,
    service_path,
    filtered_path,
    html_path,
    empty_path,
    no_match_path,
    no_match_html_path,
) = map(pathlib.Path, sys.argv[1:])


def read_report(path):
    try:
        report = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        raise AssertionError(f"JSON 报告不可读：{path}: {error}") from error
    assert isinstance(report, dict), f"JSON 报告格式错误：{path}"
    assert isinstance(report.get("groups"), list), f"JSON 报告缺少 groups：{path}"
    return report


def check_totals(report, entries, groups, description):
    assert report.get("total_entries") == entries, f"{description} 条目数错误：{report!r}"
    assert report.get("total_groups") == groups, f"{description} 分组数错误：{report!r}"


def find_group(report, level, message):
    matches = [
        group
        for group in report["groups"]
        if group.get("level") == level and message in str(group.get("message", ""))
    ]
    assert len(matches) == 1, f"找不到唯一的 {level} 分组 {message!r}：{report!r}"
    return matches[0]


def samples(group):
    values = group.get("samples")
    assert isinstance(values, list), f"错误分组缺少安全样例：{group!r}"
    assert len(values) <= 3, f"错误分组安全样例超过三条：{group!r}"
    assert "entries" not in group, f"错误分组导出了原始条目：{group!r}"
    return values


def check_sanitized(path):
    content = path.read_text(encoding="utf-8")
    for secret in ("smoke-password-secret", "smoke-api-key-secret"):
        assert secret not in content, f"报告泄露了敏感值 {secret!r}：{path}"


all_report = read_report(all_path)
check_totals(all_report, 4, 2, "时间范围")
database = find_group(all_report, "ERROR", "DatabaseError: connection pool exhausted")
gateway = find_group(all_report, "FATAL", "GatewayError: upstream unavailable")
assert database.get("count") == 2, f"跨服务错误未正确合并：{database!r}"
assert gateway.get("count") == 2, f"跨服务致命错误未正确合并：{gateway!r}"
assert database.get("services") == ["api", "worker"], f"跨服务记录缺少服务汇总：{database!r}"
locations = {
    (pathlib.Path(str(sample.get("source", ""))).name, sample.get("line_number"))
    for sample in samples(database)
}
assert locations == {("api.jsonl", 2), ("worker.jsonl", 2)}, f"时间边界或行号错误：{locations!r}"
check_sanitized(all_path)

level_report = read_report(level_path)
check_totals(level_report, 2, 1, "级别筛选")
assert all(group.get("level") == "ERROR" for group in level_report["groups"]), (
    f"--level ERROR 返回了其他级别：{level_report!r}"
)

service_report = read_report(service_path)
check_totals(service_report, 2, 2, "服务筛选")
assert all(
    group.get("services") == ["api"]
    for group in service_report["groups"]
), f"--service api 返回了其他服务：{service_report!r}"
assert all(
    pathlib.Path(str(sample.get("source", ""))).name == "api.jsonl"
    for group in service_report["groups"]
    for sample in samples(group)
), f"--service api 返回了其他来源：{service_report!r}"

filtered_report = read_report(filtered_path)
check_totals(filtered_report, 1, 1, "组合筛选")
filtered_group = find_group(filtered_report, "ERROR", "DatabaseError: connection pool exhausted")
assert filtered_group.get("count") == 1, f"服务、级别和时间组合筛选错误：{filtered_group!r}"
assert filtered_group.get("services") == ["api"], f"组合筛选服务错误：{filtered_group!r}"
assert len(samples(filtered_group)) == 1, f"组合筛选安全样例错误：{filtered_group!r}"
assert pathlib.Path(str(samples(filtered_group)[0].get("source", ""))).name == "api.jsonl"
assert samples(filtered_group)[0].get("line_number") == 2, f"起始时间边界未包含：{filtered_group!r}"
check_sanitized(filtered_path)

html = html_path.read_text(encoding="utf-8")
assert "<html" in html.lower() or "<!doctype html" in html.lower(), "HTML 报告不是完整 HTML 文档"
assert "DatabaseError: connection pool exhausted" in html, "HTML 报告缺少筛选后的错误组"
assert "api.jsonl" in html, "HTML 报告缺少来源文件"
assert "worker.jsonl" not in html, "HTML 报告忽略了 --service api 筛选"
for secret in ("smoke-password-secret", "smoke-api-key-secret"):
    assert secret not in html, f"HTML 报告泄露了敏感值 {secret!r}"

empty_report = read_report(empty_path)
check_totals(empty_report, 0, 0, "空文件")
assert empty_report["groups"] == [], f"空文件报告包含分组：{empty_report!r}"

no_match_report = read_report(no_match_path)
check_totals(no_match_report, 0, 0, "无匹配结果")
assert no_match_report["groups"] == [], f"无匹配报告包含分组：{no_match_report!r}"
empty_html = no_match_html_path.read_text(encoding="utf-8")
assert "<html" in empty_html.lower() or "<!doctype html" in empty_html.lower(), (
    "空结果 HTML 不是完整 HTML 文档"
)
assert "没有匹配" in empty_html, "空结果 HTML 缺少易读的空状态提示"
for secret in ("smoke-password-secret", "smoke-api-key-secret"):
    assert secret not in empty_html, f"空结果 HTML 泄露了敏感值 {secret!r}"

print("JSON/HTML 报告、服务/级别/时间筛选、敏感值脱敏及空状态验证通过。")
PY

printf 'Log filter report smoke test passed.\n'
