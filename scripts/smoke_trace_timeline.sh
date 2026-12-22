#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
repo_root=$(cd -- "$script_dir/.." && pwd -P)

if (( $# > 1 )); then
    printf '用法：%s [logloom-binary]\n' "${0##*/}" >&2
    exit 1
fi

if (( $# == 1 )); then
    logloom_bin=$1
elif [[ -n ${LOGLOOM_BIN:-} ]]; then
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
        printf '找不到 logloom 二进制文件，请先构建或设置 LOGLOOM_BIN。\n' >&2
        exit 1
    fi
fi

if [[ ! -x $logloom_bin ]]; then
    printf '指定的 logloom 二进制不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi
command -v python3 >/dev/null 2>&1 || {
    printf '验证 trace JSON 输出需要 python3。\n' >&2
    exit 1
}
command -v sha256sum >/dev/null 2>&1 || {
    printf '验证示例日志完整性需要 sha256sum。\n' >&2
    exit 1
}

gateway_log="$repo_root/examples/trace_timeline/gateway.jsonl"
worker_log="$repo_root/examples/trace_timeline/worker.log"
payments_log="$repo_root/examples/trace_timeline/payments.jsonl"

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-trace-timeline.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT
tmp_dir=$(cd -- "$tmp_dir" && pwd -P)

hash_manifest="$tmp_dir/examples.sha256"
json_output="$tmp_dir/trace.json"
text_output="$tmp_dir/trace.txt"
markdown_output="$tmp_dir/trace.md"
timeline_status="$tmp_dir/timeline.status"

printf '%s  %s\n' \
    '935534c0d002f8f4265a6fd87e32871c34812e46a7285f825deffe4b93916158' "$gateway_log" \
    'ade1b00f3b55a0fadbbdd2522b3b3ac2c90103fe128011f262df5e15d5e3bff1' "$worker_log" \
    'b5b1773f1aa9e0110840714c6be14f1e0f0c5b6711483848715846a1a5e4bb87' "$payments_log" \
    >"$hash_manifest"
sha256sum --check "$hash_manifest" >/dev/null

"$logloom_bin" trace \
    --request-id trace-demo-42 \
    --field trace_id \
    --json \
    "$gateway_log" \
    "$worker_log" \
    "$payments_log" \
    >"$json_output"
"$logloom_bin" trace \
    --request-id trace-demo-42 \
    --field trace_id \
    "$gateway_log" \
    "$worker_log" \
    "$payments_log" \
    >"$text_output"
"$logloom_bin" timeline \
    --request-id trace-demo-42 \
    --kind trace_id \
    --input "$gateway_log" \
    --input "$worker_log" \
    --input "$payments_log" \
    --output "$markdown_output" \
    >"$timeline_status"

python3 - "$json_output" "$text_output" "$markdown_output" "$timeline_status" "$gateway_log" "$worker_log" "$payments_log" <<'PY'
import json
import pathlib
import re
import sys


json_path, text_path, markdown_path, timeline_status_path, gateway_path, worker_path, payments_path = map(
    pathlib.Path, sys.argv[1:]
)

trail = json.loads(json_path.read_text(encoding="utf-8"))
assert trail["request_id"] == "trace-demo-42"
assert len(trail["events"]) == 6
assert len(trail["undated_events"]) == 1
assert [event["timestamp"] for event in trail["events"]] == [
    "2026-12-22T09:00:03Z",
    "2026-12-22T09:00:04Z",
    "2026-12-22T09:00:05Z",
    "2026-12-22T09:00:06Z",
    "2026-12-22T09:00:08Z",
    "2026-12-22T09:00:10Z",
]
assert [event["interval_seconds"] for event in trail["events"]] == [
    None,
    1.0,
    1.0,
    1.0,
    2.0,
    2.0,
]
assert trail["observed_time_span"] == {
    "start": "2026-12-22T09:00:03Z",
    "end": "2026-12-22T09:00:10Z",
    "duration_seconds": 7.0,
}

logs = {
    str(path): path.read_text(encoding="utf-8").splitlines()
    for path in (gateway_path, worker_path, payments_path)
}

expected_events = [
    (
        gateway_path,
        1,
        "2026-12-22T09:00:03Z",
        "INFO",
        "gateway accepted synthetic request",
    ),
    (
        worker_path,
        1,
        "2026-12-22T09:00:04Z",
        "INFO",
        "2026-12-22T09:00:04Z INFO trace_id=trace-demo-42 worker accepted synthetic job",
    ),
    (
        payments_path,
        1,
        "2026-12-22T09:00:05Z",
        "INFO",
        "synthetic payment authorization succeeded",
    ),
    (
        worker_path,
        2,
        "2026-12-22T09:00:06Z",
        "INFO",
        "2026-12-22T09:00:06Z INFO trace_id=trace-demo-42 worker loaded synthetic payload",
    ),
    (
        gateway_path,
        2,
        "2026-12-22T09:00:08Z",
        "INFO",
        "gateway returned synthetic response",
    ),
    (
        payments_path,
        2,
        "2026-12-22T09:00:10Z",
        "ERROR",
        "synthetic payment capture failed",
    ),
]
expected_undated = [
    (
        payments_path,
        3,
        None,
        "WARN",
        "synthetic payment retry scheduled without timestamp",
    )
]


def assert_event(event, expected):
    path, line_number, timestamp, level, message = expected
    source = str(path)
    assert event["source"] == source, event
    assert event["line_number"] == line_number, event
    assert event["timestamp"] == timestamp, event
    assert event["level"] == level, event
    assert event["message"] == message, event
    assert event["raw"] == logs[source][line_number - 1], event
    assert event["fields"]["trace_id"] == "trace-demo-42", event


for event, expected in zip(trail["events"], expected_events, strict=True):
    assert_event(event, expected)
for event, expected in zip(trail["undated_events"], expected_undated, strict=True):
    assert_event(event, expected)

all_events = trail["events"] + trail["undated_events"]
assert all("trace-demo-420" not in event["raw"] for event in all_events)
assert "trace-demo-420" not in json_path.read_text(encoding="utf-8")

text = text_path.read_text(encoding="utf-8")
assert "请求字段：trace_id = trace-demo-42" in text
assert "观测时间跨度：2026-12-22T09:00:03Z 至 2026-12-22T09:00:10Z（7.000 秒）" in text
assert "匹配记录：7 条" in text
for path, line_number, *_ in expected_events + expected_undated:
    marker = f"来源：{path}:{line_number}"
    assert marker in text, marker
assert text.count("时间：未知") == 1
for path, line_number, *_ in expected_events + expected_undated:
    raw = logs[str(path)][line_number - 1]
    assert raw in text, raw
assert "trace-demo-420" not in text

markdown = markdown_path.read_text(encoding="utf-8")
assert markdown_path.is_file()
assert timeline_status_path.read_text(encoding="utf-8").strip() == (
    f"请求时间线已导出（7 条）：{markdown_path}"
)
assert markdown.count("### Event ") == 7
assert re.findall(r"- Timestamp: ([^\n]+)", markdown) == [
    "2026-12-22T09:00:03Z",
    "2026-12-22T09:00:04Z",
    "2026-12-22T09:00:05Z",
    "2026-12-22T09:00:06Z",
    "2026-12-22T09:00:08Z",
    "2026-12-22T09:00:10Z",
    "[no timestamp]",
]
assert markdown.count("- Timestamp: [no timestamp]") == 1
for path, line_number, *_ in expected_events + expected_undated:
    assert f"- Source path: {path}" in markdown
    assert f"- Line number: {line_number}" in markdown
    raw = logs[str(path)][line_number - 1]
    assert raw in markdown, raw
assert "trace-demo-420" not in markdown
print("trace JSON、文本、时间线排序、来源位置和精确匹配校验通过。")
PY

sha256sum --check "$hash_manifest" >/dev/null
printf 'Trace 时间线冒烟验证通过：示例日志原始内容未被修改。\n'
