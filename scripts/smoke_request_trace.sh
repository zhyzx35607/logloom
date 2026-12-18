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

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-request-trace.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT
tmp_dir=$(cd -- "$tmp_dir" && pwd -P)

logs_dir="$tmp_dir/logs"
mkdir -p "$logs_dir/nested"
api_log="$logs_dir/api.jsonl"
worker_log="$logs_dir/worker.log"
errors_log="$logs_dir/nested/errors.jsonl"
json_output="$tmp_dir/trace.json"
text_output="$tmp_dir/trace.txt"
no_match_output="$tmp_dir/no-match.txt"

cat >"$api_log" <<'LOG'
{"timestamp":"2026-12-18T10:00:03Z","level":"INFO","request_id":"demo-42","message":"api completed"}
{"timestamp":"2026-12-18T10:00:04Z","level":"INFO","request_id":"demo-420","message":"near match"}
{"timestamp":"2026-12-18T10:00:05Z","level":"INFO","request_id":"other","message":"message mentions demo-42"}
{"level":"INFO","request_id":"demo-42","message":"api queued without timestamp"}
LOG

cat >"$worker_log" <<'LOG'
2026-12-18T10:00:01Z INFO request_id=demo-42 worker accepted
2026-12-18T10:00:04Z INFO request_id=demo-420 near match
INFO request_id=demo-42 worker queued without timestamp
2026-12-18T10:00:06Z INFO request_id=other worker message mentions demo-42
LOG

cat >"$errors_log" <<'LOG'
{"timestamp":"2026-12-18T10:00:02Z","level":"ERROR","request_id":"demo-42","message":"Traceback (most recent call):\n  File \"worker.py\", line 17, in handle\nValueError: bad payload"}
LOG

"$logloom_bin" trace --request-id demo-42 "$logs_dir" --json >"$json_output"
"$logloom_bin" trace --request-id demo-42 "$logs_dir" >"$text_output"
"$logloom_bin" trace --request-id absent-42 "$logs_dir" >"$no_match_output"

python3 - "$json_output" "$text_output" "$no_match_output" "$api_log" "$worker_log" "$errors_log" <<'PY'
import json
import pathlib
import sys

json_path, text_path, no_match_path, api_path, worker_path, errors_path = map(
    pathlib.Path, sys.argv[1:]
)

trail = json.loads(json_path.read_text(encoding="utf-8"))
assert trail["request_id"] == "demo-42"

events = trail["events"]
assert [event["timestamp"] for event in events] == [
    "2026-12-18T10:00:01Z",
    "2026-12-18T10:00:02Z",
    "2026-12-18T10:00:03Z",
], "dated events were not ordered chronologically"
assert [(event["source"], event["line_number"]) for event in events] == [
    (str(worker_path), 1),
    (str(errors_path), 1),
    (str(api_path), 1),
], "dated source paths or line numbers were not preserved"
assert [event["interval_seconds"] for event in events] == [None, 1.0, 1.0]

undated = trail["undated_events"]
assert [(event["source"], event["line_number"]) for event in undated] == [
    (str(api_path), 4),
    (str(worker_path), 3),
], "undated events were not kept separately"
assert trail["observed_time_span"] == {
    "start": "2026-12-18T10:00:01Z",
    "end": "2026-12-18T10:00:03Z",
    "duration_seconds": 2.0,
}

logs = {
    str(path): path.read_text(encoding="utf-8").splitlines()
    for path in (api_path, worker_path, errors_path)
}
for event in events + undated:
    expected_raw = logs[event["source"]][event["line_number"] - 1]
    assert event["raw"] == expected_raw, (
        f"raw text changed for {event['source']}:{event['line_number']}"
    )

stack_event = next(event for event in events if event["source"] == str(errors_path))
assert stack_event["message"] == (
    "Traceback (most recent call):\n"
    "  File \"worker.py\", line 17, in handle\n"
    "ValueError: bad payload"
), "decoded exception stack text was not preserved"

all_raw = [event["raw"] for event in events + undated]
assert all("demo-420" not in raw for raw in all_raw), "near-match ID was included"
assert all("message mentions demo-42" not in raw for raw in all_raw), (
    "unrelated IDs or message-only mentions were included"
)

text = text_path.read_text(encoding="utf-8")
assert "请求字段：request_id = demo-42" in text
assert "匹配记录：5 条" in text
for source, line in [
    (api_path, 1),
    (api_path, 4),
    (worker_path, 1),
    (worker_path, 3),
    (errors_path, 1),
]:
    marker = f"来源：{source}:{line}"
    assert marker in text, f"human output omitted {marker}"
assert text.count("时间：未知") == 2, "undated events were not visibly separated"
assert "Traceback (most recent call):" in text
assert "  File \"worker.py\", line 17, in handle" in text
assert "ValueError: bad payload" in text
assert "demo-420" not in text
assert "message mentions demo-42" not in text

no_match = no_match_path.read_text(encoding="utf-8")
assert "请求字段：request_id = absent-42" in no_match
assert "匹配记录：0 条" in no_match
assert "没有找到字段和值都精确匹配的记录" in no_match
print("trace JSON、文本和无匹配输出校验通过。")
PY

printf '请求追踪冒烟验证通过：跨文件精确匹配、时间排序、无时间记录、异常堆栈和原始位置均正确。\n'
