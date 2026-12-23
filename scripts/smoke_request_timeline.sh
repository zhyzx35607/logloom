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
        printf '找不到 logloom 二进制文件，请先构建或设置 LOGLOOM_BIN。\n' >&2
        exit 1
    fi
fi

if [[ ! -x $logloom_bin ]]; then
    printf 'LOGLOOM_BIN 不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi
command -v python3 >/dev/null 2>&1 || {
    printf '验证 JSON 输出需要 python3。\n' >&2
    exit 1
}

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-request-timeline.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

api_log="$tmp_dir/api.jsonl"
worker_log="$tmp_dir/worker.log"
trace_log="$tmp_dir/trace.log"
request_output="$tmp_dir/request.json"
trace_output="$tmp_dir/trace.json"
all_output="$tmp_dir/all.json"
context_output="$tmp_dir/context.txt"
markdown_input_dir="$tmp_dir/markdown-inputs"
markdown_output="$tmp_dir/request.md"
markdown_empty_output="$tmp_dir/no-match.md"
mkdir -p "$markdown_input_dir/nested"

cat >"$api_log" <<'LOG'
{"timestamp":"2026-12-15T10:00:05Z","level":"INFO","request_id":"shared-17","message":"api completed"}
{"timestamp":"2026-12-15T10:00:06Z","level":"WARN","request_id":"shared-170","message":"near miss"}
{"level":"INFO","request_id":"shared-17","message":"queued without timestamp"}
LOG
cat >"$worker_log" <<'LOG'
2026-12-15T10:00:01Z INFO request_id=shared-17 worker accepted
2026-12-15T10:00:02Z INFO request_id=shared-170 worker near miss
LOG
cat >"$trace_log" <<'LOG'
2026-12-15T10:00:03Z INFO trace_id=shared-17 trace observed
2026-12-15T10:00:04Z INFO request_id=shared-17 worker persisted
LOG
cp -- "$worker_log" "$markdown_input_dir/worker.log"
cp -- "$trace_log" "$markdown_input_dir/nested/trace.log"

for input in "$api_log" "$worker_log" "$trace_log" \
    "$markdown_input_dir/worker.log" "$markdown_input_dir/nested/trace.log"; do
    sha256sum "$input" >"$input.before"
done

"$logloom_bin" request-timeline shared-17 "$api_log" "$worker_log" "$trace_log" \
    --kind request_id --json >"$request_output"
"$logloom_bin" request-timeline shared-17 "$api_log" "$worker_log" "$trace_log" \
    --kind trace_id --json >"$trace_output"
"$logloom_bin" request-timeline shared-17 "$api_log" "$worker_log" "$trace_log" \
    --json >"$all_output"
"$logloom_bin" context --file "$api_log" --line 3 --before 2 --after 0 >"$context_output"

"$logloom_bin" timeline \
    --request-id shared-17 --kind request_id \
    --input "$markdown_input_dir" --input "$api_log" \
    --output "$markdown_output" >"$tmp_dir/markdown.stdout"

"$logloom_bin" timeline \
    --request-id missing --kind request_id \
    --input "$markdown_input_dir" --input "$markdown_input_dir" \
    --output "$markdown_empty_output" >"$tmp_dir/markdown-empty.stdout"

if "$logloom_bin" timeline \
    --request-id shared-17 --input "$api_log" --output "$api_log" \
    >"$tmp_dir/markdown-overwrite.stdout" 2>"$tmp_dir/markdown-overwrite.stderr"; then
    printf '请求时间线错误地允许输出覆盖输入日志。\n' >&2
    exit 1
fi

python3 - "$request_output" "$trace_output" "$all_output" "$context_output" \
    "$api_log" "$worker_log" "$trace_log" "$markdown_output" "$markdown_empty_output" \
    "$markdown_input_dir" <<'PY'
import json
import pathlib
import sys

request_path, trace_path, all_path, context_path, api_path, worker_path, trace_log_path, \
markdown_path, markdown_empty_path, markdown_input_dir = map(
    pathlib.Path, sys.argv[1:]
)

def load(path):
    return json.loads(path.read_text(encoding="utf-8"))

logs = {
    str(path): path.read_text(encoding="utf-8").splitlines()
    for path in (api_path, worker_path, trace_log_path)
}

def assert_raw_lines(events):
    for event in events:
        expected = logs[event["source"]][event["line_number"] - 1]
        assert event["raw"] == expected, (
            f"原始日志文本不一致：{event['source']}:{event['line_number']}"
        )

request = load(request_path)
assert request["request_id"] == "shared-17"
assert [event["timestamp"] for event in request["events"]] == [
    "2026-12-15T10:00:01Z",
    "2026-12-15T10:00:04Z",
    "2026-12-15T10:00:05Z",
], "request_id 事件没有按跨文件时间升序排列"
assert [(event["source"], event["line_number"]) for event in request["events"]] == [
    (str(worker_path), 1),
    (str(trace_log_path), 2),
    (str(api_path), 1),
], "来源文件或原始行号不正确"
assert [(event["source"], event["line_number"]) for event in request["undated_events"]] == [
    (str(api_path), 3),
], "无时间记录没有单独保留"
assert all("shared-170" not in event["raw"] for event in request["events"] + request["undated_events"]), (
    "同名字段的相似值被误匹配"
)
assert_raw_lines(request["events"] + request["undated_events"])
assert request["events"][1]["interval_seconds"] == 3.0
assert request["observed_time_span"]["duration_seconds"] == 4.0

trace = load(trace_path)
assert len(trace["events"]) == 1 and trace["events"][0]["timestamp"] == "2026-12-15T10:00:03Z"
assert trace["events"][0]["source"] == str(trace_log_path)
assert trace["undated_events"] == [], "trace_id 精确筛选混入了 request_id 记录"
assert_raw_lines(trace["events"])

all_events = load(all_path)
assert [event["timestamp"] for event in all_events["events"]] == [
    "2026-12-15T10:00:01Z",
    "2026-12-15T10:00:03Z",
    "2026-12-15T10:00:04Z",
    "2026-12-15T10:00:05Z",
], "未指定类型时跨类型时间线顺序不正确"
assert len(all_events["undated_events"]) == 1
assert_raw_lines(all_events["events"] + all_events["undated_events"])

expected_context = [
    f"{api_path}:1:   {logs[str(api_path)][0]}",
    f"{api_path}:2:   {logs[str(api_path)][1]}",
    f"{api_path}:3: > {logs[str(api_path)][2]}",
]
actual_context = context_path.read_text(encoding="utf-8").splitlines()
assert actual_context == expected_context, "原始上下文的来源、行号或原文不正确"

markdown = markdown_path.read_text(encoding="utf-8")
markdown_worker = markdown_input_dir / "worker.log"
markdown_trace = markdown_input_dir / "nested" / "trace.log"
markdown_events = [
    (
        "2026-12-15T10:00:01Z",
        markdown_worker,
        1,
        markdown_worker.read_text(encoding="utf-8").splitlines()[0],
    ),
    (
        "2026-12-15T10:00:04Z",
        markdown_trace,
        2,
        markdown_trace.read_text(encoding="utf-8").splitlines()[1],
    ),
    (
        "2026-12-15T10:00:05Z",
        api_path,
        1,
        logs[str(api_path)][0],
    ),
    ("[no timestamp]", api_path, 3, logs[str(api_path)][2]),
]
assert "# Request timeline" in markdown
assert "Request ID: shared-17" in markdown
assert markdown.count("### Event ") == len(markdown_events)
positions = []
for index, (timestamp, source, line_number, raw) in enumerate(markdown_events, start=1):
    marker = (
        f"### Event {index}\n\n"
        f"- Timestamp: {timestamp}\n"
        f"- Source path: {source}\n"
        f"- Line number: {line_number}\n"
        "- Raw log line:\n\n"
    )
    position = markdown.find(marker)
    assert position >= 0, f"Markdown 缺少事件 {index} 的来源、行号或时间戳"
    raw_position = markdown.find(raw, position + len(marker))
    assert raw_position >= 0, f"Markdown 缺少事件 {index} 的原始日志文本"
    positions.append(position)
assert positions == sorted(positions), "Markdown 事件没有按时间顺序排列"
assert markdown.count(markdown_trace.read_text(encoding="utf-8").splitlines()[0]) == 0, (
    "--kind request_id 错误混入 trace_id 记录"
)

empty_markdown = markdown_empty_path.read_text(encoding="utf-8")
assert "# Request timeline" in empty_markdown
assert "Request ID: missing" in empty_markdown
assert "## Events" in empty_markdown
assert "### Event " not in empty_markdown, "没有匹配时仍输出了事件"
print("JSON 校验通过：乱序升序、同名字段精确匹配、无时间记录、来源行号及逐行原文。")
print("上下文校验通过：api.jsonl 第 1–3 行原文及第 3 行定位均正确。")
print("Markdown 校验通过：递归输入、重复输入参数、时间顺序、精确类型筛选、来源行号、原始行及空结果。")
PY

for input in "$api_log" "$worker_log" "$trace_log" \
    "$markdown_input_dir/worker.log" "$markdown_input_dir/nested/trace.log"; do
    sha256sum --check "$input.before" >/dev/null
done

printf '请求时间线冒烟验证通过：原始日志内容未被修改。\n'
