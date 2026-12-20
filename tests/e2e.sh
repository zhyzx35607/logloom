#!/usr/bin/env bash
set -euo pipefail

target_dir="${CARGO_TARGET_DIR:-target}"
binary="${1:-$target_dir/debug/logloom}"
if [[ "$binary" == target/* && "$target_dir" != target ]]; then
  binary="$target_dir/${binary#target/}"
fi
if [[ ! -x "$binary" ]]; then
  cargo build --quiet --bin logloom
  [[ $# -gt 0 ]] || binary="$target_dir/debug/logloom"
fi
binary="$(cd "$(dirname "$binary")" && pwd)/$(basename "$binary")"

temporary_dir="$(mktemp -d "${TMPDIR:-/tmp}/logloom-e2e.XXXXXX")"
server_pid=''
appender_pid=''
cleanup() {
  [[ -z "$appender_pid" ]] || { kill "$appender_pid" 2>/dev/null || true; wait "$appender_pid" 2>/dev/null || true; }
  [[ -z "$server_pid" ]] || { kill "$server_pid" 2>/dev/null || true; wait "$server_pid" 2>/dev/null || true; }
  rm -rf "$temporary_dir"
}
trap cleanup EXIT

api_log="$temporary_dir/api.log"
worker_log="$temporary_dir/worker.log"
plain_log="$temporary_dir/plain.log"
diagnostic_json_log="$temporary_dir/diagnostic.jsonl"
diagnostic_text_log="$temporary_dir/diagnostic-text.log"
diagnostic_export="$temporary_dir/diagnostic-export.md"
diagnostic_export_repeat="$temporary_dir/diagnostic-export-repeat.md"
pagination_log="$temporary_dir/pagination.jsonl"
insights_log="$temporary_dir/level-insights.log"
trail_api_log="$temporary_dir/request-api.log"
trail_worker_log="$temporary_dir/request-worker.log"
trail_gateway_log="$temporary_dir/request-gateway.log"
server_log="$temporary_dir/server.log"
append_trigger="$temporary_dir/append.trigger"
bookmark_store="$temporary_dir/bookmarks.json"
saved_search_store="$temporary_dir/saved-searches.json"
comparison_before="$temporary_dir/comparison-before.jsonl"
comparison_after="$temporary_dir/comparison-after.jsonl"
request_dir="$temporary_dir/request-logs"
mkdir -p "$request_dir"
request_api_log="$request_dir/api.jsonl"
request_worker_log="$request_dir/worker.log"
printf '%s\n' \
  '{"timestamp":"2026-12-10T09:00:00Z","level":"info","msg":"api 启动","service":"api"}' \
  '{"timestamp":"2026-12-10T10:00:00Z","level":"error","msg":"数据库连接失败","service":"api"}' > "$api_log"
printf '%s\n' '{"timestamp":"2026-12-11T10:00:00Z","level":"warn","msg":"缓存刷新","service":"worker"}' > "$worker_log"
printf '%s\n' '[2026-12-10T11:00:00Z] INFO 普通日志时间戳识别' > "$plain_log"
printf '%s\n' \
  '{"timestamp":"2026-12-12T09:59:59Z","level":"INFO","msg":"json 上下文前"}' \
  '{"timestamp":"2026-12-12T10:00:01Z","level":"ERROR","msg":"诊断故障 json 命中"}' \
  '{"timestamp":"2026-12-12T10:00:02Z","level":"INFO","msg":"json 上下文后"}' > "$diagnostic_json_log"
printf '%s\n' \
  '2026-12-12T09:59:59Z INFO text 上下文前' \
  '2026-12-12T10:00:03Z ERROR 诊断故障 text 命中' \
  '2026-12-12T10:00:04Z INFO text 上下文后' > "$diagnostic_text_log"
python3 - "$pagination_log" <<'PY'
import json
import sys

with open(sys.argv[1], 'w', encoding='utf-8') as log_file:
    for index in range(123):
        row = {
            'timestamp': f'2026-12-12T10:00:{index % 60:02d}Z',
            'level': 'INFO',
            'msg': f'pagination-probe unique-row-{index:03d}',
        }
        log_file.write(json.dumps(row, ensure_ascii=False) + '\n')
PY
printf '%s\n' \
  '2026-12-10T08:00:00Z ERROR 请求失败 request_id=req-before' \
  '2026-12-10T08:01:00Z WARN 队列消费异常' \
  '2026-12-10T08:02:00Z ERROR 缓存连接失败' \
  '2026-12-10T08:02:00Z ERROR 缓存连接失败' \
  '2026-12-10T08:03:00Z ERROR 旧版认证失败' > "$comparison_before"
printf '%s\n' \
  '2026-12-11T09:00:00Z ERROR 请求失败 request_id=req-after' \
  '2026-12-10T08:01:00Z WARN 队列消费异常' \
  '2026-12-10T08:01:00Z WARN 队列消费异常' \
  '2026-12-10T08:02:00Z ERROR 缓存连接失败' \
  '2026-12-10T08:04:00Z ERROR 新版认证失败' > "$comparison_after"
printf '%s\n' \
  '{"timestamp":"2026-12-10T11:00:00Z","level":"debug","msg":"级别统计调试记录"}' \
  '{"timestamp":"2026-12-10T12:10:00Z","level":"info","msg":"级别统计信息记录一"}' \
  '{"timestamp":"2026-12-10T12:10:05Z","level":"warn","msg":"级别统计警告记录"}' \
  '{"timestamp":"2026-12-10T12:10:10Z","level":"error","msg":"峰值错误记录一"}' \
  '{"timestamp":"2026-12-10T12:10:15Z","level":"error","msg":"峰值错误记录二"}' \
  '{"timestamp":"2026-12-10T12:50:00Z","level":"info","msg":"级别统计信息记录二"}' \
  '{"timestamp":"2026-12-10T13:00:00Z","level":"error","msg":"级别统计末尾错误"}' > "$insights_log"
printf '%s\n' \
  '{"timestamp":"2026-12-12T10:00:04Z","level":"ERROR","request_id":"req-0010","msg":"子串干扰 api"}' \
  '{"timestamp":"2026-12-12T10:00:03Z","level":"INFO","request_id":"req-001","msg":"api 响应"}' \
  '{"timestamp":"2026-12-12T10:00:01Z","level":"ERROR","request_id":"req-001","msg":"数据库连接失败"}' \
  '{"timestamp":"2026-12-12T10:00:05Z","level":"ERROR","request_id":"req-0010","msg":"子串干扰 api 后续"}' > "$request_api_log"
printf '%s\n' \
  '2026-12-12T10:00:02Z WARN request_id=req-001 worker 接收' \
  '2026-12-12T10:00:00Z INFO request_id=req-002 其他请求' \
  '2026-12-12T10:00:04Z ERROR request_id=req-001 worker 处理失败' > "$request_worker_log"
printf '%s\n' \
  '{"timestamp":"2026-12-12T10:00:03Z","level":"INFO","request_id":"req-42","msg":"api 响应"}' \
  '{"timestamp":"2026-12-12T10:00:02Z","level":"INFO","request_id":"other-8","msg":"其他请求"}' \
  '{"request_id":"req-42","level":"WARN","msg":"api 缺少时间"}' > "$trail_api_log"
printf '%s\n' \
  '{"timestamp":"2026-12-12T10:00:01Z","level":"DEBUG","trace_id":"req-42","msg":"worker 接收"}' \
  '{"timestamp":"2026-12-12T10:00:02Z","level":"ERROR","trace_id":"other-8","msg":"其他 worker 请求"}' > "$trail_worker_log"
printf '%s\n' \
  '{"timestamp":"2026-12-12T10:00:02Z","level":"INFO","trace_id":"req-42","msg":"gateway 路由"}' \
  '[2026-12-12T10:00:04Z] INFO trace=txt-9 自定义文本编号' > "$trail_gateway_log"

# 核实原有一次性读取、JSON 字段筛选和文本行时间戳识别仍然可用。
main_help="$("$binary" --help 2>&1)"
grep -Fq 'logloom request --field <字段> --value <值>' <<< "$main_help"
grep -Fq 'request          按字段和值精确查找跨文件请求记录' <<< "$main_help"
check="$("$binary" "$api_log" --check 2>&1)"
grep -Fq '读取 2 条日志' <<< "$check"
grep -Fq '数据库连接失败' <<< "$check"
grep -Fq '筛选' <<< "$check"

# 真实 JSONL 与文本日志组合导出筛选条件、命中行和逐来源上下文。
diagnostic_result="$("$binary" diagnostic-export "$diagnostic_json_log" "$diagnostic_text_log" \
  --output "$diagnostic_export" --query '诊断故障' --level ERROR \
  --from 2026-12-12T10:00:00Z --to 2026-12-12T10:00:03Z --before 1 --after 1 2>&1)"
grep -Fq '命中 2 条' <<< "$diagnostic_result"
grep -Fq '日志可能含敏感信息，未自动脱敏，请在分享前检查。' <<< "$diagnostic_result"
python3 - "$diagnostic_export" "$diagnostic_json_log" "$diagnostic_text_log" <<'PY'
import os
import sys

report_path, json_log, text_log = sys.argv[1:]
with open(report_path, encoding='utf-8') as report_file:
    report = report_file.read()
assert report.startswith('# 日志诊断片段\n'), report
assert '日志可能含敏感信息，未自动脱敏，请在分享前检查。' in report, report
assert '- 查询 `诊断故障`' in report, report
assert '- 级别 `ERROR`' in report, report
assert '- 起始时间 `2026-12-12T10:00:00Z`' in report, report
assert '- 结束时间 `2026-12-12T10:00:03Z`' in report, report
assert '- 命中行数 2' in report, report
assert '- 上下文窗口 前 1 行，后 1 行' in report, report
json_name, text_name = map(os.path.basename, (json_log, text_log))
assert f'- 来源文件 `{json_name}`、`{text_name}`\n' in report, report
assert json_log not in report and text_log not in report, report
assert report.count('\n#### 命中 —') == 2, report
assert report.count('\n#### 上下文 —') == 4, report
for source in (json_name, text_name):
    assert f'### 来源 `{source}`\n' in report, report
    for number, kind in enumerate(('上下文', '命中', '上下文'), start=1):
        assert f'#### {kind} — `{source}`:{number}\n' in report, report
for entry in ('json 命中', 'json 上下文前', 'json 上下文后',
              'text 命中', 'text 上下文前', 'text 上下文后'):
    assert entry in report, (entry, report)
PY

# 相同输入和筛选条件应生成逐字一致的报告。
"$binary" diagnostic-export "$diagnostic_json_log" "$diagnostic_text_log" \
  --output "$diagnostic_export_repeat" --query '诊断故障' --level ERROR \
  --from 2026-12-12T10:00:00Z --to 2026-12-12T10:00:03Z --before 1 --after 1 >/dev/null
cmp "$diagnostic_export" "$diagnostic_export_repeat"

# 新进程重新加载报告，并从上下文命令复现其导出内容。
reloaded_export="$("$binary" "$diagnostic_export" --check 2>&1)"
grep -Fq '检查通过：读取' <<< "$reloaded_export"
reloaded_context="$("$binary" context --file "$diagnostic_export" --line 1 --before 0 --after 100 2>&1)"
for expected in '命中行数 2' '#### 命中 —' '#### 上下文 —' \
  'json 命中' 'json 上下文前' 'json 上下文后' 'text 命中' 'text 上下文前' 'text 上下文后'; do
  grep -Fq "$expected" <<< "$reloaded_context"
done

# 用真实混合日志核对 Python、Java 事件边界、摘要次数和原始物理行号。
python3 - "$binary" "$PWD/tests/fixtures/stacktrace.log" <<'PY'
import json
import subprocess
import sys

binary, fixture = sys.argv[1:]
help_text = subprocess.check_output([binary, 'stacktraces', '--help'], text=True)
assert '用法：' in help_text and '--summary' in help_text and '--json' in help_text, help_text
result = json.loads(subprocess.check_output([binary, 'stacktraces', fixture, '--json'], text=True))
assert result['total'] == 3, result
counts = {row['summary']: row['count'] for row in result['summaries']}
assert counts == {'ValueError: bad payload': 2,
                  'java.lang.IllegalStateException: cache unavailable': 1}, counts
events = result['events']
assert [(event['kind'], event['start_line'], event['end_line']) for event in events] == [
    ('python_traceback', 2, 7), ('java_exception', 10, 14), ('python_traceback', 17, 20),
], events
original = open(fixture, encoding='utf-8').read().splitlines()
for event in events:
    expected = original[event['start_line'] - 1:event['end_line']]
    assert event['raw'].splitlines() == expected, event
    assert [line['line_number'] for line in event['lines']] == list(
        range(event['start_line'], event['end_line'] + 1)), event
    assert [line['text'] for line in event['lines']] == expected, event
assert events[0]['summary'] == events[2]['summary'] == 'ValueError: bad payload'
assert 'raise ValueError("bad payload")' in events[0]['raw'], events[0]
assert 'Caused by: java.net.SocketTimeoutException: timed out' in events[1]['raw'], events[1]
filtered = json.loads(subprocess.check_output([
    binary, 'stacktraces', fixture, '--summary', 'ValueError: bad payload', '--json',
], text=True))
assert filtered['total'] == 2 and len(filtered['events']) == 2, filtered
assert {row['summary']: row['count'] for row in filtered['summaries']} == {
    'ValueError: bad payload': 2,
}, filtered
text_filtered = subprocess.check_output([
    binary, 'stacktraces', fixture, '--summary', 'ValueError: bad payload',
], text=True)
assert '堆栈事件：2 次，1 种异常摘要' in text_filtered, text_filtered
PY

# 用真实临时日志运行 CLI 对比，逐项核对新增、消失、变化、匹配及文件行号。
comparison_output="$($binary compare "$comparison_before" "$comparison_after" 2>&1)"
grep -Fq '消息组统计：新增 1，消失 1，次数增多 1，次数减少 1，未变化 1' <<< "$comparison_output"
grep -Fq '新增（仅右侧）（1 个消息组）' <<< "$comparison_output"
grep -Fq '消失（仅左侧）（1 个消息组）' <<< "$comparison_output"
grep -Fq '次数增多（1 个消息组）' <<< "$comparison_output"
grep -Fq '次数减少（1 个消息组）' <<< "$comparison_output"
grep -Fq "$comparison_after:2 | $(sed -n '2p' "$comparison_after")" <<< "$comparison_output"
grep -Fq "$comparison_before:2 | $(sed -n '2p' "$comparison_before")" <<< "$comparison_output"
grep -Fq "$comparison_before:3 | $(sed -n '3p' "$comparison_before")" <<< "$comparison_output"
grep -Fq "$comparison_after:3 | $(sed -n '3p' "$comparison_after")" <<< "$comparison_output"
grep -Fq "$comparison_before:4 | $(sed -n '4p' "$comparison_before")" <<< "$comparison_output"
grep -Fq "$comparison_after:4 | $(sed -n '4p' "$comparison_after")" <<< "$comparison_output"
grep -Fq "$comparison_before:5 | $(sed -n '5p' "$comparison_before")" <<< "$comparison_output"
grep -Fq "$comparison_after:5 | $(sed -n '5p' "$comparison_after")" <<< "$comparison_output"

# 使用真实 CLI 递归查询目录，核对精确字段值、跨文件时间排序和原始来源行。
python3 - "$binary" "$request_dir" "$request_api_log" "$request_worker_log" <<'PY'
import subprocess
import sys

binary, request_dir, api_log, worker_log = sys.argv[1:]
output = subprocess.check_output([
    binary, 'request', '--field', 'request_id', '--value', 'req-001', request_dir,
], text=True)
assert '请求字段：request_id = req-001' in output, output
assert '匹配记录：4 条' in output, output

api_lines = open(api_log, encoding='utf-8').read().splitlines()
worker_lines = open(worker_log, encoding='utf-8').read().splitlines()
expected = [
    (api_log, 3, '2026-12-12T10:00:01Z', 'ERROR', api_lines[2]),
    (worker_log, 1, '2026-12-12T10:00:02Z', 'WARN', worker_lines[0]),
    (api_log, 2, '2026-12-12T10:00:03Z', 'INFO', api_lines[1]),
    (worker_log, 3, '2026-12-12T10:00:04Z', 'ERROR', worker_lines[2]),
]
actual = []
for section in output.split('\n来源：')[1:]:
    lines = section.splitlines()
    source, line_number = lines[0].rsplit(':', 1)
    timestamp = lines[1].split('：', 1)[1]
    level = lines[2].split('：', 1)[1]
    original_location = lines[4].split('：', 1)[1]
    raw = lines[5].split('：', 1)[1]
    assert original_location == f'{source}:{line_number}', section
    actual.append((source, int(line_number), timestamp, level, raw))
assert actual == expected, (actual, expected, output)
PY

# 中文起止时间选项应保留范围内日志，并排除开始时间之前的记录。
time_filtered="$("$binary" "$api_log" --起始时间 2026-12-10T09:30:00Z --结束时间 2026-12-10T10:00:00Z 2>&1)"
grep -Fq '时间范围筛选结果（1 条）' <<< "$time_filtered"
grep -Fq '数据库连接失败' <<< "$time_filtered"
if grep -Fq 'api 启动' <<< "$time_filtered"; then
  printf '时间范围筛选错误地保留了边界之前的日志\n' >&2
  exit 1
fi
stdin_filtered="$(cat "$api_log" | "$binary" - --起始时间 2026-12-10T09:30:00Z --结束时间 2026-12-10T10:00:00Z 2>&1)"
grep -Fq '时间范围筛选结果（1 条）' <<< "$stdin_filtered"
grep -Fq 'stdin:2: ' <<< "$stdin_filtered"

# 英文别名应能跨多个文件统一筛选，并保留各文件来源位置。
multi_file_filtered="$("$binary" "$api_log" "$worker_log" --from 2026-12-10T09:30:00Z --to 2026-12-11T10:00:00Z 2>&1)"
grep -Fq '时间范围筛选结果（2 条）' <<< "$multi_file_filtered"
grep -Fq "$api_log:2: " <<< "$multi_file_filtered"
grep -Fq "$worker_log:1: " <<< "$multi_file_filtered"
if grep -Fq "$api_log:1: " <<< "$multi_file_filtered"; then
  printf '多文件时间范围筛选错误地保留了边界之前的日志\n' >&2
  exit 1
fi

# 级别筛选需返回原始行；范围统计包含级别计数、峰值和可跳转的来源位置。
level_filtered="$("$binary" "$insights_log" --level ERROR 2>&1)"
grep -Fq '峰值错误记录一' <<< "$level_filtered"
grep -Fq '峰值错误记录二' <<< "$level_filtered"
grep -Fq '级别统计末尾错误' <<< "$level_filtered"
for line_number in 4 5 7; do
  raw_line="$(sed -n "${line_number}p" "$insights_log")"
  grep -Fq "$insights_log:$line_number: $raw_line" <<< "$level_filtered"
done
if grep -Fq '级别统计信息记录' <<< "$level_filtered" || grep -Fq '级别统计警告记录' <<< "$level_filtered"; then
  printf '日志级别筛选错误地保留了非 ERROR 日志\n' >&2
  exit 1
fi
# 按文件和行号可直接读取命中行前后的真实原文，并标明目标行。
context_output="$("$binary" context --file "$insights_log" --line 4 --before 2 --after 2 2>&1)"
for line_number in 2 3 4 5 6; do
  raw_line="$(sed -n "${line_number}p" "$insights_log")"
  line_prefix="$insights_log:$line_number:"
  if ! grep -Fq "$raw_line" <<< "$context_output" || ! grep -Fq "$line_prefix" <<< "$context_output"; then
    printf '上下文缺少第 %s 行或原文不一致\n' "$line_number" >&2
    exit 1
  fi
done
grep -Fq "$insights_log:4: > $(sed -n '4p' "$insights_log")" <<< "$context_output"
if grep -Fq "$insights_log:1:" <<< "$context_output" || grep -Fq "$insights_log:7:" <<< "$context_output"; then
  printf '上下文返回了指定范围以外的日志\n' >&2
  exit 1
fi
bounded_levels="$("$binary" "$insights_log" --level ERROR --from 2026-12-10T12:10:10Z --to 2026-12-10T12:10:15Z 2>&1)"
grep -Fq '峰值错误记录一' <<< "$bounded_levels"
grep -Fq '峰值错误记录二' <<< "$bounded_levels"
if grep -Fq '级别统计末尾错误' <<< "$bounded_levels"; then
  printf '级别和时间范围筛选错误地保留了范围外日志\n' >&2
  exit 1
fi
level_summary="$("$binary" "$insights_log" --level-stats --from 2026-12-10T11:00:00Z --to 2026-12-10T13:00:00Z 2>&1)"
grep -Fq '级别统计（7 条）：' <<< "$level_summary"
for expected in 'DEBUG: 1 条' 'INFO: 2 条' 'WARN: 1 条' 'ERROR: 3 条' '时间段峰值：ERROR 4 条，范围 [' "$insights_log:2:"; do
  grep -Fq "$expected" <<< "$level_summary"
done

LOGLOOM_BOOKMARKS="$bookmark_store" LOGLOOM_SAVED_SEARCHES="$saved_search_store" \
  "$binary" --follow "$api_log" "$worker_log" "$plain_log" "$insights_log" \
  "$PWD/tests/fixtures/stacktrace.log" --no-open > "$server_log" 2>&1 &
server_pid=$!
base_url=''
for _ in $(seq 1 100); do
  if [[ -f "$server_log" ]]; then
    base_url="$(grep -m1 -o 'http://127\.0\.0\.1:[0-9]*/?follow=1' "$server_log" || true)"
  fi
  [[ -n "$base_url" ]] && break
  if ! kill -0 "$server_pid" 2>/dev/null; then cat "$server_log" >&2; exit 1; fi
  sleep 0.1
done
if [[ -z "$base_url" ]]; then
  cat "$server_log" >&2
  printf '等待实时日志工作台启动超时\n' >&2
  exit 1
fi

python3 - "$api_log" "$worker_log" "$append_trigger" <<'PY' &
import json
import sys
import time

api_log, worker_log, append_trigger = sys.argv[1:]
rows = [
    (api_log, {"timestamp": "2026-12-10T10:01:00Z", "level": "INFO", "msg": "实时关键字 api 已就绪", "service": "api"}),
    (worker_log, {"timestamp": "2026-12-10T10:01:00Z", "level": "WARN", "msg": "实时关键字 worker 延迟", "service": "worker"}),
    (api_log, {"timestamp": "2026-12-10T10:02:00Z", "level": "ERROR", "msg": "实时故障数据库连接失败", "service": "api"}),
]
while not __import__('os').path.exists(append_trigger):
    time.sleep(0.05)
for path, row in rows:
    time.sleep(0.5)
    with open(path, 'a', encoding='utf-8') as log_file:
        log_file.write(json.dumps(row, ensure_ascii=False) + '\n')
        log_file.flush()
PY
appender_pid=$!

python3 - "$base_url" "$api_log" "$worker_log" "$plain_log" "$insights_log" "$append_trigger" "$bookmark_store" "$saved_search_store" "$binary" "$PWD/tests/fixtures" "$server_pid" "$temporary_dir/restarted-server.log" "$trail_api_log" "$trail_worker_log" "$trail_gateway_log" "$comparison_before" "$comparison_after" "$diagnostic_json_log" "$diagnostic_text_log" "$pagination_log" <<'PY'
import csv
import io
import json
import os
import re
import signal
import subprocess
import sys
import time
from datetime import datetime, timezone
import urllib.parse
import urllib.request

base_url, api_log, worker_log, plain_log, insights_log, append_trigger, bookmark_store, saved_search_store, binary, fixture_dir, server_pid, restarted_server_log, trail_api_log, trail_worker_log, trail_gateway_log, comparison_before, comparison_after, diagnostic_json_log, diagnostic_text_log, pagination_log = sys.argv[1:]
root = base_url.split('?', 1)[0].rstrip('/')

def request_at(server_root, path, method='GET', body=None):
    encoded = None if body is None else json.dumps(body, ensure_ascii=False).encode()
    headers = {} if encoded is None else {'Content-Type': 'application/json'}
    http_request = urllib.request.Request(server_root + path, data=encoded, headers=headers, method=method)
    with urllib.request.urlopen(http_request, timeout=3) as response:
        return response.read().decode()

def request(path, method='GET', body=None):
    return request_at(root, path, method, body)

def get(path):
    return request(path)

def api(path):
    return json.loads(get(path))

# 使用三份真实临时日志启动独立工作台，核实 CLI 与 HTTP API 对同一请求返回一致轨迹。
trail_server_log = os.path.join(os.path.dirname(append_trigger), 'request-trail-server.log')
trail_env = os.environ.copy()
trail_env['LOGLOOM_BOOKMARKS'] = os.path.join(os.path.dirname(append_trigger), 'request-trail-bookmarks.json')
trail_env['LOGLOOM_SAVED_SEARCHES'] = os.path.join(os.path.dirname(append_trigger), 'request-trail-searches.json')
with open(trail_server_log, 'w', encoding='utf-8') as output:
    trail_server = subprocess.Popen(
        [binary, trail_api_log, trail_worker_log, trail_gateway_log, '--no-open'],
        env=trail_env,
        stdout=output,
        stderr=subprocess.STDOUT,
    )
try:
    trail_url = ''
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        with open(trail_server_log, encoding='utf-8') as output:
            startup_log = output.read()
        match = re.search(r'http://127\.0\.0\.1:[0-9]+/', startup_log)
        if match:
            trail_url = match.group(0)
            break
        if trail_server.poll() is not None:
            raise AssertionError(f'请求轨迹工作台提前退出：\n{startup_log}')
        time.sleep(0.1)
    assert trail_url, '等待请求轨迹工作台启动超时'
    trail_root = trail_url.rstrip('/')
    trail_files = [trail_api_log, trail_worker_log, trail_gateway_log]

    page = request_at(trail_root, '/')
    app_script = request_at(trail_root, '/app.js')
    assert 'id="request-trail-form"' in page and 'id="request-trail-events"' in page, page
    assert 'class="quiet-action request-trail-jump"' in app_script, app_script
    assert "elements.requestTrailEvents.addEventListener('click'" in app_script, app_script
    assert 'jumpToRequestTrailEvent(button)' in app_script and '/api/locate?${params}' in app_script, app_script
    assert 'state.expanded.add(number(entry.id))' in app_script and 'renderResults()' in app_script, app_script

    cli_help = subprocess.check_output(
        [binary, 'request-trail', '--help'], text=True,
    )
    assert '用法：' in cli_help and 'request_id' in cli_help and '--pattern' in cli_help, cli_help
    cli_text = subprocess.check_output(
        [binary, 'request-trail', 'req-42', *trail_files], text=True,
    )
    assert '按时间排列' in cli_text and '距上一事件 1.000 秒' in cli_text, cli_text
    assert '无可识别时间的记录' in cli_text and 'api 缺少时间' in cli_text, cli_text

    cli_trail = json.loads(subprocess.check_output(
        [binary, 'request-trail', 'req-42', *trail_files, '--json'],
        text=True,
    ))
    trail_params = urllib.parse.urlencode({'id': 'req-42'})
    api_trail = json.loads(request_at(trail_root, '/api/request-trail?' + trail_params))
    expected = [
        (trail_worker_log, 1, '2026-12-12T10:00:01Z', 'DEBUG'),
        (trail_gateway_log, 1, '2026-12-12T10:00:02Z', 'INFO'),
        (trail_api_log, 1, '2026-12-12T10:00:03Z', 'INFO'),
    ]
    for trail in (cli_trail, api_trail):
        assert trail['request_id'] == 'req-42', trail
        assert len(trail['events']) == len(expected), trail
        assert [
            (event['source'], event['line_number'], event['timestamp'], event['level'])
            for event in trail['events']
        ] == expected, trail
        assert [event['interval_seconds'] for event in trail['events']] == [None, 1.0, 1.0], trail
        assert len(trail['undated_events']) == 1, trail
        undated = trail['undated_events'][0]
        assert (undated['source'], undated['line_number'], undated['timestamp']) == (trail_api_log, 3, None), undated

    assert cli_trail == api_trail, (cli_trail, api_trail)
    timeline = json.loads(request_at(trail_root, '/api/timeline?' + urllib.parse.urlencode({
        'source': trail_api_log, 'granularity': 'hour',
    })))
    assert (timeline['granularity'], timeline['timestamped_count'], timeline['untimestamped_count']) == (
        'hour', 2, 1,
    ), timeline
    assert len(timeline['buckets']) == 1 and timeline['buckets'][0]['count'] == 2 \
        and timeline['buckets'][0]['end'] - timeline['buckets'][0]['start'] == 3600, timeline
    undated = api_trail['undated_events'][0]
    undated_search = json.loads(request_at(trail_root, '/api/search?' + urllib.parse.urlencode({
        'source': trail_api_log, 'untimestamped': '1',
    })))
    assert undated_search['total'] == 1 and len(undated_search['results']) == 1, undated_search
    undated_result = undated_search['results'][0]
    assert (undated_result['id'], undated_result['source'], undated_result['line_number'],
            undated_result['timestamp'], undated_result['raw']) == (
        undated['id'], trail_api_log, 3, None, undated['raw'],
    ), undated_result
    export = request_at(trail_root, '/api/export?' + urllib.parse.urlencode({
        'source': trail_api_log, 'untimestamped': '1',
    }))
    exported_rows = list(csv.DictReader(io.StringIO(export)))
    assert len(exported_rows) == 1 and (
        exported_rows[0]['id'], exported_rows[0]['source'], exported_rows[0]['line_number'],
        exported_rows[0]['timestamp'], exported_rows[0]['raw'],
    ) == (str(undated['id']), trail_api_log, '3', '', undated['raw']), exported_rows
    for event in [*api_trail['events'], *api_trail['undated_events']]:
        location = json.loads(request_at(trail_root, '/api/locate?' + urllib.parse.urlencode({
            'source': event['source'], 'line_number': event['line_number'],
        })))['entry']
        assert (location['id'], location['source'], location['line_number'], location['raw']) == (
            event['id'], event['source'], event['line_number'], event['raw'],
        ), (location, event)
        context = json.loads(request_at(trail_root, '/api/context?' + urllib.parse.urlencode({
            'id': event['id'], 'before': 0, 'after': 0,
        })))['results']
        raw_line = open(event['source'], encoding='utf-8').read().splitlines()[event['line_number'] - 1]
        assert len(context) == 1, context
        assert context[0]['source'] == event['source'], context
        assert context[0]['line_number'] == event['line_number'], context
        assert context[0]['raw'] == raw_line == event['raw'], (context, raw_line, event)

    custom_cli = json.loads(subprocess.check_output([
        binary, 'request-trail', 'txt-9', *trail_files, '--pattern', r'trace=([A-Za-z0-9-]+)', '--json',
    ], text=True))
    assert len(custom_cli['events']) == 1 and custom_cli['events'][0]['source'] == trail_gateway_log, custom_cli
    assert custom_cli['events'][0]['line_number'] == 2, custom_cli
    custom_params = urllib.parse.urlencode({'id': 'txt-9', 'pattern': r'trace=([A-Za-z0-9-]+)'})
    custom_api = json.loads(request_at(trail_root, '/api/request-trail?' + custom_params))
    assert custom_api['events'] == custom_cli['events'], (custom_cli, custom_api)
finally:
    trail_server.terminate()
    try:
        trail_server.wait(timeout=3)
    except subprocess.TimeoutExpired:
        trail_server.kill()
        trail_server.wait(timeout=3)

# 用两份固定样例验证 JSON 字段与常见键值文本可在真实 CLI 和网页中自动串联。
fixture_trail_files = [
    os.path.join(fixture_dir, 'request-api.jsonl'),
    os.path.join(fixture_dir, 'request-worker.log'),
]
fixture_trail_cli = json.loads(subprocess.check_output(
    [binary, 'request-trail', 'checkout-17', *fixture_trail_files, '--json'], text=True,
))
fixture_events = [
    (fixture_trail_files[0], 1, '2026-12-12T10:15:00.000Z'),
    (fixture_trail_files[1], 1, '2026-12-12T10:15:00.250Z'),
    (fixture_trail_files[1], 3, '2026-12-12T10:15:00.900Z'),
]
assert [
    (event['source'], event['line_number'], event['timestamp'])
    for event in fixture_trail_cli['events']
] == fixture_events, fixture_trail_cli
assert [event['interval_seconds'] for event in fixture_trail_cli['events']] == [None, 0.25, 0.65], fixture_trail_cli
assert len(fixture_trail_cli['undated_events']) == 1, fixture_trail_cli
assert fixture_trail_cli['undated_events'][0]['line_number'] == 3, fixture_trail_cli
other_fixture_cli = json.loads(subprocess.check_output(
    [binary, 'request-trail', 'checkout-99', *fixture_trail_files, '--json'], text=True,
))
assert [(event['source'], event['line_number']) for event in other_fixture_cli['events']] == [
    (fixture_trail_files[0], 2), (fixture_trail_files[1], 2),
], other_fixture_cli

fixture_server_log = os.path.join(os.path.dirname(append_trigger), 'request-fixtures-server.log')
with open(fixture_server_log, 'w', encoding='utf-8') as output:
    fixture_server = subprocess.Popen(
        [binary, *fixture_trail_files, '--no-open'], stdout=output, stderr=subprocess.STDOUT,
    )
try:
    fixture_url = ''
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        with open(fixture_server_log, encoding='utf-8') as output:
            startup_log = output.read()
        match = re.search(r'http://127\.0\.0\.1:[0-9]+/', startup_log)
        if match:
            fixture_url = match.group(0)
            break
        if fixture_server.poll() is not None:
            raise AssertionError(f'样例日志工作台提前退出：\n{startup_log}')
        time.sleep(0.1)
    assert fixture_url, '等待样例日志工作台启动超时'
    fixture_root = fixture_url.rstrip('/')
    fixture_page = request_at(fixture_root, '/')
    fixture_script = request_at(fixture_root, '/app.js')
    assert 'id="request-trail-form"' in fixture_page, fixture_page
    assert 'request-trail-link' in fixture_script and 'loadRequestTrail(link.dataset.requestTrail, { usePattern: false, kind: link.dataset.requestTrailKind, field: \'\' })' in fixture_script, fixture_script
    fixture_web = json.loads(request_at(fixture_root, '/api/request-trail?' + urllib.parse.urlencode({'id': 'checkout-17'})))
    assert fixture_web == fixture_trail_cli, (fixture_web, fixture_trail_cli)
    for event in fixture_web['events']:
        located = json.loads(request_at(fixture_root, '/api/locate?' + urllib.parse.urlencode({
            'source': event['source'], 'line_number': event['line_number'],
        })))['entry']
        assert (located['source'], located['line_number'], located['raw']) == (
            event['source'], event['line_number'], event['raw'],
        ), (located, event)
finally:
    fixture_server.terminate()
    try:
        fixture_server.wait(timeout=3)
    except subprocess.TimeoutExpired:
        fixture_server.kill()
        fixture_server.wait(timeout=3)

pagination_server_log = os.path.join(os.path.dirname(append_trigger), 'pagination-server.log')
pagination_env = os.environ.copy()
pagination_env['LOGLOOM_BOOKMARKS'] = os.path.join(os.path.dirname(append_trigger), 'pagination-bookmarks.json')
pagination_env['LOGLOOM_SAVED_SEARCHES'] = os.path.join(os.path.dirname(append_trigger), 'pagination-searches.json')
with open(pagination_server_log, 'w', encoding='utf-8') as output:
    pagination_server = subprocess.Popen(
        [binary, diagnostic_json_log, diagnostic_text_log, pagination_log, '--no-open'],
        env=pagination_env,
        stdout=output,
        stderr=subprocess.STDOUT,
    )
try:
    pagination_url = ''
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        with open(pagination_server_log, encoding='utf-8') as output:
            startup_log = output.read()
        match = re.search(r'http://127\.0\.0\.1:[0-9]+/', startup_log)
        if match:
            pagination_url = match.group(0)
            break
        if pagination_server.poll() is not None:
            raise AssertionError(f'分页测试工作台提前退出：\n{startup_log}')
        time.sleep(0.1)
    assert pagination_url, '等待分页测试工作台启动超时'
    pagination_root = pagination_url.rstrip('/')
    pagination_page = request_at(pagination_root, '/')
    pagination_script = request_at(pagination_root, '/app.js')
    unique_row = 'pagination-probe unique-row-000'
    assert unique_row not in pagination_page and unique_row not in pagination_script, \
        '网页资源内嵌了完整日志内容'
    assert 'const PAGE_SIZE = 50;' in pagination_script, pagination_script
    assert 'params.set(\'limit\', String(PAGE_SIZE))' in pagination_script, pagination_script
    assert 'params.set(\'offset\', String(append ? state.offset : 0))' in pagination_script, pagination_script

    def search_page(offset):
        params = urllib.parse.urlencode({
            'q': 'pagination-probe', 'source': pagination_log,
            'limit': 50, 'offset': offset,
        })
        return json.loads(request_at(pagination_root, '/api/search?' + params))

    first_page = search_page(0)
    second_page = search_page(50)
    third_page = search_page(100)
    for result_page in (first_page, second_page, third_page):
        assert result_page['total'] == 123, result_page
    assert [item['line_number'] for item in first_page['results']] == list(range(1, 51)), first_page
    assert [item['line_number'] for item in second_page['results']] == list(range(51, 101)), second_page
    assert [item['line_number'] for item in third_page['results']] == list(range(101, 124)), third_page
    assert all(item['source'] == pagination_log for result_page in (
        first_page, second_page, third_page,
    ) for item in result_page['results']), '分页结果包含其他来源日志'
    assert all(unique_row not in item['raw'] for item in first_page['results'][1:]), first_page
    assert first_page['results'][0]['raw'].find(unique_row) >= 0, first_page

    export_params = urllib.parse.urlencode({
        'q': '诊断故障', 'level': 'ERROR',
        'from': '2026-12-12T10:00:00Z', 'to': '2026-12-12T10:00:03Z',
        'before': 1, 'after': 1,
    })
    with urllib.request.urlopen(
        pagination_root + '/api/diagnostic-export?' + export_params, timeout=3,
    ) as response:
        assert response.status == 200, response.status
        assert response.headers.get_content_type() == 'text/markdown', response.headers
        assert 'attachment' in response.headers.get('Content-Disposition', '').lower(), response.headers
        http_export = response.read().decode('utf-8')
    assert http_export.startswith('# 日志诊断片段\n'), http_export
    assert '日志可能含敏感信息，未自动脱敏，请在分享前检查。' in http_export, http_export
    assert '- 查询 `诊断故障`' in http_export, http_export
    assert '- 命中行数 2' in http_export, http_export
    assert '- 上下文窗口 前 1 行，后 1 行' in http_export, http_export
    assert http_export.count('\n#### 命中 —') == 2, http_export
    assert http_export.count('\n#### 上下文 —') == 4, http_export
    for path in (diagnostic_json_log, diagnostic_text_log):
        assert f'#### 命中 — `{os.path.basename(path)}`:2\n' in http_export, http_export
        assert path not in http_export, http_export
    for expected in ('json 命中', 'json 上下文前', 'json 上下文后',
                     'text 命中', 'text 上下文前', 'text 上下文后'):
        assert expected in http_export, (expected, http_export)
    assert unique_row not in http_export, '导出包含筛选范围外的分页日志'
finally:
    pagination_server.terminate()
    try:
        pagination_server.wait(timeout=3)
    except subprocess.TimeoutExpired:
        pagination_server.kill()
        pagination_server.wait(timeout=3)

meta = api('/api/meta')
assert meta['count'] == 32 and len(meta['sources']) == 5, meta
initial_count = meta['count']
initial_sources = {source['name']: source['count'] for source in meta['sources']}
fixture_log = os.path.join(fixture_dir, 'stacktrace.log')
assert initial_sources == {
    api_log: 2, worker_log: 1, plain_log: 1, insights_log: 7, fixture_log: 21,
}, initial_sources

# HTTP 事件列表需保留异常事件边界、原始行号和按摘要统计的次数。
events_response = api('/api/events?' + urllib.parse.urlencode({'source': fixture_log}))
assert events_response['total'] == 3, events_response
assert {item['summary']: item['count'] for item in events_response['summaries']} == {
    'ValueError: bad payload': 2,
    'java.lang.IllegalStateException: cache unavailable': 1,
}, events_response
events = events_response['events']
assert [(event['kind'], event['start_line'], event['end_line']) for event in events] == [
    ('python_traceback', 2, 7), ('java_exception', 10, 14), ('python_traceback', 17, 20),
], events
assert all(event['source'] == fixture_log for event in events), events
assert [event['occurrence_count'] for event in events] == [2, 1, 2], events
for event in events:
    expected = open(fixture_log, encoding='utf-8').read().splitlines()[
        event['start_line'] - 1:event['end_line']
    ]
    assert [line['raw'] for line in event['lines']] == expected, event

# 堆栈内部的函数名搜索必须映射回完整异常事件；上下文接口仍可读前后原始日志。
stack_search = api('/api/search?' + urllib.parse.urlencode({
    'source': fixture_log, 'q': 'retry_job',
}))
assert stack_search['total'] == 1 and len(stack_search['results']) == 1, stack_search
stack_result = stack_search['results'][0]
assert stack_result['line_number'] == 17 and stack_result['occurrence_count'] == 2, stack_result
assert stack_result['event']['summary'] == 'ValueError: bad payload', stack_result
assert 'retry_job' in stack_result['event']['raw'] and 'ValueError: bad payload' in stack_result['event']['raw'], stack_result
context = api('/api/context?' + urllib.parse.urlencode({
    'source': fixture_log, 'line_number': 17, 'before': 1, 'after': 4,
}))['results']
assert [row['line_number'] for row in context] == list(range(16, 22)), context
original = open(fixture_log, encoding='utf-8').read().splitlines()
assert all(row['source'] == fixture_log and row['raw'] == original[row['line_number'] - 1]
           for row in context), context
assert context[0]['raw'].endswith('retry started') and context[-1]['raw'].endswith('retry aborted'), context

# 级别统计 API 返回当前文件计数和时间峰值；峰值首条 id 可回到原始日志行。
insight_params = urllib.parse.urlencode({
    'source': insights_log,
    'from': '2026-12-10T11:00:00Z',
    'to': '2026-12-10T13:00:00Z',
    'buckets': 24,
})
insights = api('/api/level-insights?' + insight_params)
assert insights['total'] == 7, insights
level_counts = {item['level']: item['count'] for item in insights['levels']}
assert level_counts == {'DEBUG': 1, 'ERROR': 3, 'INFO': 2, 'WARN': 1}, insights
for level, count in level_counts.items():
    filtered_level = api('/api/search?' + urllib.parse.urlencode({
        'source': insights_log,
        'from': '2026-12-10T11:00:00Z',
        'to': '2026-12-10T13:00:00Z',
        'level': level,
    }))
    assert filtered_level['total'] == count, (level, count, filtered_level)
peak = insights['peaks'][0]
assert peak['count'] == 4 and peak['peak_level'] == 'ERROR', peak
assert peak['levels'] == {'ERROR': 2, 'INFO': 1, 'WARN': 1}, peak
assert peak['level_first_ids']['ERROR'] is not None, peak
peak_context = api('/api/context?' + urllib.parse.urlencode({
    'id': peak['first_id'], 'before': 0, 'after': 0,
}))['results']
assert len(peak_context) == 1 and peak_context[0]['source'] == insights_log, peak_context
assert peak_context[0]['line_number'] == 2
assert peak_context[0]['raw'] == '{"timestamp":"2026-12-10T12:10:00Z","level":"info","msg":"级别统计信息记录一"}', peak_context

params = urllib.parse.urlencode({
    'q': '数据库连接失败', 'level': 'error', 'field': 'service', 'value': 'api',
})
filtered = api('/api/search?' + params)
assert filtered['total'] == 1 and filtered['results'][0]['message'] == '数据库连接失败', filtered
# 真实 ERROR 搜索结果的 ID 可直接用于上下文读取，行号和原始日志与文件完全一致。
error_results = api('/api/search?' + urllib.parse.urlencode({
    'source': insights_log,
    'level': 'ERROR',
}))
assert error_results['total'] == 3, error_results
target_error = next(row for row in error_results['results'] if row['line_number'] == 4)
error_context = api('/api/context?' + urllib.parse.urlencode({
    'id': target_error['id'], 'before': 2, 'after': 2,
}))['results']
assert [row['line_number'] for row in error_context] == [2, 3, 4, 5, 6], error_context
for row in error_context:
    expected = open(insights_log, encoding='utf-8').read().splitlines()[row['line_number'] - 1]
    assert row['raw'] == expected and row['source'] == insights_log, (row, expected)
assert sum(row['id'] == target_error['id'] for row in error_context) == 1, error_context
date_filter = urllib.parse.urlencode({'to': '2026-12-10'})
date_results = api('/api/search?' + date_filter)
assert date_results['total'] == 10, date_results
assert all(row['timestamp'] and row['source'] != fixture_log
           for row in date_results['results']), date_results
undated_stack = api('/api/search?' + urllib.parse.urlencode({
    'source': fixture_log, 'q': 'retry_job', 'to': '2026-12-10',
}))
assert undated_stack['total'] == 0 and undated_stack['results'] == [], undated_stack
context = api('/api/context?id=1&before=1&after=1')['results']
assert [entry['id'] for entry in context] == [0, 1], context
plain = api('/api/search?q=' + urllib.parse.quote('普通日志时间戳识别'))
assert plain['total'] == 1 and plain['results'][0]['timestamp'] == '2026-12-10T11:00:00Z', plain

# 时间轴异常桶能够跳到错误行，并用现有上下文接口取回邻近日志。
timeline = api('/api/timeline')['buckets']
error_bucket = next((bucket for bucket in timeline if bucket['errors'] > 0), None)
assert error_bucket and error_bucket['first_error_id'] is not None, timeline
filtered_timeline = api('/api/timeline?' + urllib.parse.urlencode({
    'q': '数据库连接失败', 'level': 'ERROR',
}))['buckets']
assert sum(bucket['count'] for bucket in filtered_timeline) == 1 \
    and sum(bucket['errors'] for bucket in filtered_timeline) == 1, filtered_timeline
to_input = lambda value: datetime.fromtimestamp(value, timezone.utc).isoformat(timespec='milliseconds').replace('+00:00', 'Z')
bucket_results = api('/api/search?' + urllib.parse.urlencode({
    'from': to_input(error_bucket['start']), 'to': to_input(error_bucket['end']),
}))
assert any(entry['id'] == error_bucket['first_error_id'] for entry in bucket_results['results']), bucket_results
time_context = api('/api/context?' + urllib.parse.urlencode({
    'id': error_bucket['first_error_id'], 'before': 1, 'after': 1,
}))['results']
assert any(entry['id'] == error_bucket['first_error_id'] and entry['level'].lower() == 'error'
           for entry in time_context), time_context
assert any(entry['id'] < error_bucket['first_error_id'] for entry in time_context), time_context

# 普通日志可收藏，服务立即将备注、原位置和上下文写入持久化文件。
request('/api/bookmarks', 'POST', {'id': 1, 'note': '排查数据库连接池'})
bookmarks = api('/api/bookmarks')['results']
assert len(bookmarks) == 1, bookmarks
ordinary = bookmarks[0]
assert ordinary['source'] == api_log and ordinary['line_number'] == 2, ordinary
assert ordinary['timestamp'] == '2026-12-10T10:00:00Z', ordinary
assert ordinary['note'] == '排查数据库连接池' and ordinary['context'], ordinary
assert any(line['line_number'] == 2 and '数据库连接失败' in line['raw'] for line in ordinary['context']), ordinary

with open(append_trigger, 'w', encoding='utf-8'):
    pass
deadline = time.monotonic() + 8
live = []
while time.monotonic() < deadline:
    live = api(f'/api/tail?after={initial_count - 1}')['results']
    if len(live) == 3:
        break
    time.sleep(0.1)
assert [row['level'] for row in live] == ['INFO', 'WARN', 'ERROR'], live
assert [row['source'] for row in live] == [api_log, worker_log, api_log], live
assert [row['line_number'] for row in live] == [3, 2, 4], live

def search(**filters):
    query = urllib.parse.urlencode(filters)
    return api('/api/search?' + query)

assert search(q='实时关键字')['total'] == 2
for level, message, source in [
    ('INFO', '实时关键字 api 已就绪', api_log),
    ('WARN', '实时关键字 worker 延迟', worker_log),
    ('ERROR', '实时故障数据库连接失败', api_log),
]:
    result = search(level=level)
    assert any(row['message'] == message and row['source'] == source for row in result['results']), result
assert search(source=api_log)['total'] == 4
combined = search(q='实时故障', level='ERROR', source=api_log)
assert combined['total'] == 1 and combined['results'][0]['message'] == '实时故障数据库连接失败', combined

updated_meta = api('/api/meta')
updated_sources = {source['name']: source['count'] for source in updated_meta['sources']}
assert updated_meta['count'] == initial_count + 3 and updated_sources == {
    api_log: 4, worker_log: 2, plain_log: 1, insights_log: 7, fixture_log: 21,
}, updated_meta
live_insights = api('/api/level-insights?' + urllib.parse.urlencode({'source': api_log}))
live_counts = {item['level']: item['count'] for item in live_insights['levels']}
assert live_insights['total'] == 4 and live_counts == {'ERROR': 2, 'INFO': 2}, live_insights
for level, count in live_counts.items():
    filtered_level = api('/api/search?' + urllib.parse.urlencode({'source': api_log, 'level': level}))
    assert filtered_level['total'] == count, (level, count, filtered_level)

# 实时追加的日志同样可收藏并从文件、关键词筛选。CLI 独立进程读取到同一份落盘线索。
request('/api/bookmarks', 'POST', {'id': initial_count + 2, 'note': '实时故障线索'})
request('/api/bookmarks', 'POST', {'id': initial_count + 1, 'note': 'worker 延迟线索'})
bookmarks = api('/api/bookmarks')['results']
assert len(bookmarks) == 3, bookmarks
live_bookmark = next(item for item in bookmarks if item['line_number'] == 4)
assert live_bookmark['source'] == api_log and live_bookmark['timestamp'], live_bookmark
assert live_bookmark['message'] == '实时故障数据库连接失败', live_bookmark
assert live_bookmark['note'] == '实时故障线索' and live_bookmark['context'], live_bookmark
worker_bookmark = next(item for item in bookmarks if item['source'] == worker_log)
assert worker_bookmark['line_number'] == 2 and worker_bookmark['level'] == 'WARN', worker_bookmark
assert worker_bookmark['note'] == 'worker 延迟线索', worker_bookmark
filtered_bookmarks = api('/api/bookmarks?' + urllib.parse.urlencode({'source': api_log, 'q': '实时故障线索'}))['results']
assert len(filtered_bookmarks) == 1 and filtered_bookmarks[0]['line_number'] == 4, filtered_bookmarks
source_bookmarks = api('/api/bookmarks?' + urllib.parse.urlencode({'source': worker_log}))
assert source_bookmarks['total'] == 1 and source_bookmarks['results'][0]['note'] == 'worker 延迟线索', source_bookmarks
note_bookmarks = api('/api/bookmarks?' + urllib.parse.urlencode({'q': 'worker 延迟线索'}))
assert note_bookmarks['total'] == 1 and note_bookmarks['results'][0]['source'] == worker_log, note_bookmarks
error_bookmarks = api('/api/bookmarks?' + urllib.parse.urlencode({'level': 'ERROR'}))
assert error_bookmarks['total'] == 2, error_bookmarks
assert {(item['source'], item['line_number']) for item in error_bookmarks['results']} == {
    (api_log, 2), (api_log, 4),
}, error_bookmarks

for bookmark in (ordinary, live_bookmark, worker_bookmark):
    located = api('/api/locate?' + urllib.parse.urlencode({
        'source': bookmark['source'], 'line_number': bookmark['line_number'],
    }))['entry']
    assert located['source'] == bookmark['source'] and located['line_number'] == bookmark['line_number'], located
    assert located['timestamp'] == bookmark['timestamp'] and located['raw'] == bookmark['raw'], located

cli = subprocess.check_output([
    binary, 'bookmarks', '--file', api_log, '--query', '实时故障线索', '--json', '--store', bookmark_store,
], text=True)
cli_bookmarks = json.loads(cli)
assert len(cli_bookmarks) == 1 and cli_bookmarks[0]['line_number'] == 4, cli_bookmarks
assert cli_bookmarks[0]['context'] and cli_bookmarks[0]['note'] == '实时故障线索', cli_bookmarks

request('/api/bookmarks?id=1', 'DELETE')
remaining = api('/api/bookmarks')['results']
assert {(item['source'], item['line_number']) for item in remaining} == {
    (api_log, 4), (worker_log, 2),
}, remaining

# 上传两份 JSONL 样例日志，供后续的保存搜索和重启检查使用。
def import_log(name):
    with open(f'{fixture_dir}/{name}', encoding='utf-8') as fixture:
        content = fixture.read()
    result = request('/api/import', 'POST', {'name': name, 'content': content})
    imported = json.loads(result)
    assert imported.get('source') == name and imported.get('count') > 0, imported
    return imported['source']

baseline = import_log('release-normal.jsonl')
candidate = import_log('release-failure.jsonl')
imported_meta = api('/api/meta')
assert {source['name'] for source in imported_meta['sources']} >= {baseline, candidate}, imported_meta

# 使用与 CLI 相同的两份临时日志走网页导入和归组比较入口。
def import_comparison_file(path, source_name):
    with open(path, encoding='utf-8') as log_file:
        content = log_file.read()
    result = json.loads(request('/api/import', 'POST', {
        'name': source_name,
        'content': content,
    }))
    assert result['count'] == 5, result
    return result['source']

web_baseline = import_comparison_file(comparison_before, 'comparison-before-from-cli.jsonl')
web_candidate = import_comparison_file(comparison_after, 'comparison-after-from-cli.jsonl')
comparison = api('/api/compare?' + urllib.parse.urlencode({
    'baseline': web_baseline, 'candidate': web_candidate,
}))
assert comparison['counts'] == {
    'added': 1, 'removed': 1, 'increased': 1, 'decreased': 1, 'unchanged': 1,
}, comparison
groups_by_kind = {group['kind']: group for group in comparison['groups']}
assert set(groups_by_kind) == {'added', 'removed', 'increased', 'decreased', 'unchanged'}, comparison

def assert_web_entry(group, side, line_number, source, raw):
    entry = next(entry for entry in group[f'{side}_entries']
                 if entry['line_number'] == line_number)
    assert (entry['source'], entry['line_number'], entry['raw']) == (source, line_number, raw), entry

assert_web_entry(groups_by_kind['added'], 'right', 5, web_candidate, '2026-12-10T08:04:00Z ERROR 新版认证失败')
assert_web_entry(groups_by_kind['removed'], 'left', 5, web_baseline, '2026-12-10T08:03:00Z ERROR 旧版认证失败')
assert groups_by_kind['increased']['left_count'] == 1 and groups_by_kind['increased']['right_count'] == 2, groups_by_kind['increased']
assert_web_entry(groups_by_kind['increased'], 'left', 2, web_baseline, '2026-12-10T08:01:00Z WARN 队列消费异常')
assert_web_entry(groups_by_kind['increased'], 'right', 3, web_candidate, '2026-12-10T08:01:00Z WARN 队列消费异常')
assert groups_by_kind['decreased']['left_count'] == 2 and groups_by_kind['decreased']['right_count'] == 1, groups_by_kind['decreased']
assert_web_entry(groups_by_kind['decreased'], 'left', 4, web_baseline, '2026-12-10T08:02:00Z ERROR 缓存连接失败')
assert_web_entry(groups_by_kind['decreased'], 'right', 4, web_candidate, '2026-12-10T08:02:00Z ERROR 缓存连接失败')
assert groups_by_kind['unchanged']['left_count'] == groups_by_kind['unchanged']['right_count'] == 1, groups_by_kind['unchanged']
assert_web_entry(groups_by_kind['unchanged'], 'left', 1, web_baseline, '2026-12-10T08:00:00Z ERROR 请求失败 request_id=req-before')
assert_web_entry(groups_by_kind['unchanged'], 'right', 1, web_candidate, '2026-12-11T09:00:00Z ERROR 请求失败 request_id=req-after')

# 关闭动态归一化后，请求编号不同的两行应拆成新增和消失组，原文位置仍可追查。
exact_comparison = api('/api/compare?' + urllib.parse.urlencode({
    'baseline': web_baseline, 'candidate': web_candidate, 'normalize': '0',
}))
assert exact_comparison['counts'] == {
    'added': 2, 'removed': 2, 'increased': 1, 'decreased': 1, 'unchanged': 0,
}, exact_comparison
exact_by_kind = {kind: [group for group in exact_comparison['groups'] if group['kind'] == kind]
                 for kind in ('added', 'removed')}
request_id = lambda group: any('request_id=req-' in entry['raw'] for side in ('left', 'right')
                               for entry in group[f'{side}_entries'])
assert any(request_id(group) and group['right_entries'][0]['raw'].endswith('request_id=req-after')
           for group in exact_by_kind['added']), exact_by_kind
assert any(request_id(group) and group['left_entries'][0]['raw'].endswith('request_id=req-before')
           for group in exact_by_kind['removed']), exact_by_kind

# 执行网页实际的筛选、展开和 Markdown 导出函数，核对筛选结果和清单中的行号、原文数量。
web_result = json.dumps(comparison, ensure_ascii=False)
exact_web_result = json.dumps(exact_comparison, ensure_ascii=False)
subprocess.run(['node', '-e', r''' 
const fs = require('fs');
const app = fs.readFileSync(process.argv[1], 'utf8');
const result = JSON.parse(process.argv[2]);
const exactResult = JSON.parse(process.argv[3]);
function sourceOf(name) {
  const match = app.match(new RegExp(`  (?:async )?function ${name}\\([^\\n]*\\) \\{[\\s\\S]*?\\n  \\}`));
  if (!match) throw new Error(`缺少网页函数 ${name}`);
  return match[0];
}
const state = {
  compareResults: result.groups,
  compareExpanded: new Set(),
};
const elements = {
  compareKindFilter: { value: '' },
  compareLevelFilter: { value: '' },
  compareExport: { disabled: false },
  compareResults: { innerHTML: '', setAttribute() {} },
  compareBaseline: { value: result.left_source },
  compareCandidate: { value: result.right_source },
  compareNormalize: { checked: true },
  compareStatus: { classList: { add() {}, remove() {} }, textContent: '' },
  compareRun: { disabled: false },
};
const asArray = value => Array.isArray(value) ? value : [];
const number = value => Number(value) || 0;
const formatCount = value => String(value);
const escapeHtml = value => String(value ?? '').replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;').replaceAll("'", '&#39;');
const compareEntries = (item, side) => asArray(item[`${side}_entries`]);
const compareLevel = item => String(item.level || compareEntries(item, 'left')[0]?.level || compareEntries(item, 'right')[0]?.level || '未标记').trim().toUpperCase();
const filteredCompareRows = Function('elements', 'state', 'compareLevel', `return (${sourceOf('filteredCompareRows')})`)(elements, state, compareLevel);
const renderCompare = Function('elements', 'state', 'asArray', 'number', 'formatCount', 'escapeHtml', 'compareEntries', 'compareLevel', 'filteredCompareRows', `return (${sourceOf('renderCompare')})`)(elements, state, asArray, number, formatCount, escapeHtml, compareEntries, compareLevel, filteredCompareRows);
const updateCompareLevelOptions = Function('elements', 'compareLevel', 'escapeHtml', `return (${sourceOf('updateCompareLevelOptions')})`)(elements, compareLevel, escapeHtml);
const exportCompareMarkdown = Function('elements', 'state', 'compareEntries', 'compareLevel', 'filteredCompareRows', 'formatCount', `return (${sourceOf('exportCompareMarkdown')})`)(elements, state, compareEntries, compareLevel, filteredCompareRows, formatCount);
const runCompare = Function('elements', 'state', 'api', 'asArray', 'number', 'updateCompareLevelOptions', 'renderCompare', 'formatCount', `return (${sourceOf('runCompare')})`)(elements, state, async path => {
  elements.lastCompareRequest = path;
  return exactResult;
}, asArray, number, updateCompareLevelOptions, renderCompare, formatCount);
const compareClickSource = app.match(/  elements\.compareResults\.addEventListener\('click', (\(event\) => \{[\s\S]*?\n  \})\);/)?.[1];
if (!compareClickSource) throw new Error('缺少对比结果点击处理器');
let locatedEntry;
let locateFallbackSource;
const handleCompareClick = Function('state', 'number', 'elements', 'compareEntries', 'renderCompare', 'jumpToCompareEntry', `return ${compareClickSource}`)(state, number, elements, compareEntries, renderCompare, (entry, source) => {
  locatedEntry = entry;
  locateFallbackSource = source;
});
const clickCompareAction = (action, index, extra = {}) => handleCompareClick({
  target: { closest() { return { dataset: { action, index: String(index), ...extra } }; } },
});

async function verifyCompareUi() {
  const addedIndex = result.groups.findIndex(group => group.kind === 'added');
  if (addedIndex < 0) throw new Error('缺少新增组');
  elements.compareKindFilter.value = 'added';
  elements.compareLevelFilter.value = 'ERROR';
  if (filteredCompareRows().length !== 1) throw new Error('组合变化类型和级别筛选没有筛出唯一新增组');
  renderCompare();
  if (!elements.compareResults.innerHTML.includes('class="diff-group added"')
      || elements.compareResults.innerHTML.includes('class="diff-group removed"')) {
    throw new Error('组合筛选渲染了不匹配的对比组');
  }

  elements.compareKindFilter.value = '';
  elements.compareLevelFilter.value = '';
  renderCompare();
  const increasedIndex = result.groups.findIndex(group => group.kind === 'increased');
  if (increasedIndex < 0) throw new Error('缺少增多组');
  clickCompareAction('toggle-diff', increasedIndex);
  const increased = result.groups[increasedIndex];
  for (const entry of [...increased.left_entries, ...increased.right_entries]) {
    if (!elements.compareResults.innerHTML.includes(`${entry.source}:${entry.line_number}`)
        || !elements.compareResults.innerHTML.includes(entry.raw)) {
      throw new Error(`展开对比组缺少原文位置：${entry.source}:${entry.line_number}`);
    }
  }
  clickCompareAction('diff-search', increasedIndex, { side: 'left', entryIndex: '0' });
  if (locatedEntry !== increased.left_entries[0] || locateFallbackSource !== result.left_source) {
    throw new Error('“在日志中查看”没有定位到基准日志原文');
  }

elements.compareKindFilter.value = 'added';
elements.compareLevelFilter.value = 'ERROR';
renderCompare();
let savedBlob;
let savedLink;
const previousURL = global.URL;
global.URL = { createObjectURL(blob) { savedBlob = blob; return 'blob:test'; }, revokeObjectURL() {} };
let clicked = false;
global.document = { createElement() { savedLink = { click() { clicked = true; }, remove() {} }; return savedLink; }, body: { append() {} } };
exportCompareMarkdown();
const markdown = await savedBlob.text();
const addedGroup = result.groups[addedIndex];
const addedEntry = addedGroup.right_entries[0];
if (!markdown.includes('当前结果：1 个消息组，包含 1 条原始日志')
    || !markdown.includes(`${addedEntry.source}:${addedEntry.line_number}`)
    || !markdown.includes(addedEntry.raw)
    || markdown.includes('旧版认证失败')) {
  throw new Error('筛选后的 Markdown 内容或原文数量不正确');
}
if (!markdown.includes('归一化常见动态字段：开启') || !clicked || savedLink.download !== 'logloom-compare.md') {
  throw new Error('Markdown 下载属性或归一化说明不正确');
}

const normalizeChangeSource = app.match(/  elements\.compareNormalize\.addEventListener\('change', (\(\) => \{[\s\S]*?\n  \})\);/)?.[1];
if (!normalizeChangeSource) throw new Error('缺少归一化选项变更处理器');
const handleNormalizeChange = Function('state', 'elements', `return ${normalizeChangeSource}`)(state, elements);
elements.compareNormalize.checked = false;
handleNormalizeChange();
if (!elements.compareExport.disabled || !elements.compareStatus.textContent.includes('请重新比较')) {
  throw new Error('更改归一化选项后仍允许导出旧结果');
}
await runCompare();
if (!elements.lastCompareRequest.includes('normalize=0') || state.compareResults !== exactResult.groups) {
  throw new Error('关闭归一化后没有通过 runCompare 请求并应用精确对比结果');
}
if (elements.compareExport.disabled) throw new Error('完成精确对比后没有恢复导出');
if (!elements.compareStatus.textContent.includes('对比完成')) throw new Error('网页没有报告精确对比已完成');
global.URL = previousURL;
}

verifyCompareUi().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
''', os.path.abspath('web/app.js'), web_result, exact_web_result], check=True)

# 同一消息从 INFO 升为 ERROR 时，摘要应明确返回两侧级别变化。
level_baseline = json.loads(request('/api/import', 'POST', {
    'name': 'level-before.jsonl',
    'content': '{"level":"info","msg":"依赖调用失败"}\n',
}))['source']
level_candidate = json.loads(request('/api/import', 'POST', {
    'name': 'level-after.jsonl',
    'content': '{"level":"error","msg":"依赖调用失败"}\n',
}))['source']
level_results = api('/api/compare?' + urllib.parse.urlencode({
    'baseline': level_baseline, 'candidate': level_candidate,
}))
assert level_results['counts'] == {
    'added': 1, 'removed': 1, 'increased': 0, 'decreased': 0, 'unchanged': 0,
}, level_results
assert {group['kind'] for group in level_results['groups']} == {'added', 'removed'}, level_results

html = get('/')
javascript = get('/app.js')
assert 'id="timeline-chart"' in html, '网页缺少时间轴概览'
assert "api(`/api/timeline?${timelineParams()}`)" in javascript and 'timeline-bucket' in javascript, \
    '时间轴未按搜索条件加载可点击区间'
assert 'id="timeline-granularity"' in html and 'id="timeline-untimestamped"' in html, \
    '网页缺少时间轴粒度或无时间戳筛选控件'
for behavior in (
    'values.granularity = elements.timelineGranularity.value',
    "untimestamped: state.untimestampedOnly ? '1' : ''",
    "elements.timelineGranularity.addEventListener('change', () => {",
    "elements.timelineUntimestamped.addEventListener('click'",
):
    assert behavior in javascript, f'时间轴控件未接入：{behavior}'
timeline_click = re.search(r"elements\.timelineChart\.addEventListener\(['\"]click['\"]", javascript)
assert timeline_click and 'selectTimelineBucket(bucket)' in javascript[timeline_click.start():timeline_click.start() + 900], \
    '点击时间轴区间没有调用筛选处理'
timeline_handler = re.search(
    r"async function selectTimelineBucket\(bucket\) \{([\s\S]*?)\n  \}\n\n",
    javascript,
)
assert timeline_handler, '网页缺少时间轴区间筛选处理'
timeline_body = timeline_handler.group(1)
for behavior in (
    'bucket.start', 'bucket.end', 'bucket.first_error_id',
    'state.timelineSelection =', 'await search();', 'toggleContext(entry, cardElement)',
):
    assert behavior in timeline_body, f'时间轴点击处理缺少行为：{behavior}'
assert '/api/context?id=' in javascript, '时间轴异常区间没有读取日志上下文'
for control in ('id="source-filter"', 'id="tail-pause-button"', 'id="follow-latest"', 'id="tail-new-count"'):
    assert control in html, f'网页缺少控件：{control}'
for behavior in ('toggleTailPause', 'tailPending', 'appendTailEntries', 'scrollToLatest', 'startFollowing'):
    assert behavior in javascript, f'网页缺少实时追踪逻辑：{behavior}'
assert re.search(
    r"const initialParams = new URLSearchParams\(window\.location\.search\);",
    javascript,
) and re.search(r"const startFollowing = initialParams\.get\('follow'\) === '1';", javascript), \
    '网页没有从 ?follow=1 读取 CLI 自动跟随参数'
startup = re.search(r"async function start\(\) \{([\s\S]*?)\n  \}\n\n  start\(\);", javascript)
assert startup, '网页缺少初始化流程'
startup_body = startup.group(1)
search_position = startup_body.find('await search();')
follow_start = re.search(
    r"if \(startFollowing\) \{\s*elements\.followLatest\.checked = true;\s*toggleTail\(\);",
    startup_body,
)
assert search_position >= 0 and follow_start and follow_start.start() > search_position, \
    '网页初始化后没有自动勾选跟随最新并启动实时追踪'
for behavior in ('data-action="bookmark"', 'data-action="note"', 'data-action="jump"', 'data-action="remove"', 'jumpToBookmark'):
    assert behavior in javascript, f'网页缺少书签线索入口或定位逻辑：{behavior}'
assert 'id="bookmarks-view"' in html and '排查线索' in html, '网页缺少独立排查线索页'
assert '日志对比' in html and '/api/compare' in javascript and '/api/import' in javascript, '网页缺少两份日志对比入口或本地文件导入功能'
for control in ('id="save-search-button"', 'id="saved-search-list"'):
    assert control in html, f'网页缺少常用搜索控件：{control}'
for behavior in ('/api/saved-searches', 'data-action="run"', 'data-action="rename"', 'data-action="delete"'):
    assert behavior in javascript, f'网页缺少常用搜索操作：{behavior}'
saved_search_replay = re.search(
    r"function runSavedSearch\(savedSearch\) \{([\s\S]*?)\n  \}",
    javascript,
)
assert saved_search_replay, '网页缺少恢复已保存搜索条件的处理'
saved_search_replay_body = saved_search_replay.group(1)
for behavior in (
    "elements.query.value = savedSearch.query ?? savedSearch.q ?? '';",
    "selectOption(elements.level, savedSearch.level || '', savedSearch.level || '');",
    "selectOption(elements.source, savedSearch.source || '', savedSearch.source || '');",
    "elements.from.value = '';",
    "elements.to.value = '';",
    "elements.field.value = '';",
    "elements.value.value = '';",
    "setView('logs');",
    'search();',
):
    assert behavior in saved_search_replay_body, f'恢复已保存搜索时缺少行为：{behavior}'

# 保存真实示例日志的组合条件，重命名和删除另一条搜索，再重启服务验证 Web 与 CLI 仍可执行。
saved_searches = api('/api/saved-searches')['results']
assert saved_searches == [], saved_searches
created = json.loads(request('/api/saved-searches', 'POST', {
    'name': '连接池异常',
    'query': '数据库连接池耗尽',
    'level': 'ERROR',
    'source': candidate,
}))['search']
assert created['source'] == candidate and created['query'] == '数据库连接池耗尽', created
request(f"/api/saved-searches/{urllib.parse.quote(created['id'], safe='')}", 'PATCH', {
    'name': '数据库连接池错误',
})
created = next(item for item in api('/api/saved-searches')['results'] if item['id'] == created['id'])
assert created['name'] == '数据库连接池错误', created
discarded = json.loads(request('/api/saved-searches', 'POST', {
    'name': '待删除搜索', 'query': '缓存刷新', 'level': '', 'source': candidate,
}))['search']
request(f"/api/saved-searches/{urllib.parse.quote(discarded['id'], safe='')}", 'DELETE')
assert [item['id'] for item in api('/api/saved-searches')['results']] == [created['id']]
first_run = json.loads(request(
    f"/api/saved-searches/{urllib.parse.quote(created['id'], safe='')}/run", 'POST',
))
assert first_run['total'] == 1, first_run
assert first_run['results'][0]['line_number'] == 6, first_run
assert first_run['results'][0]['level'].lower() == 'error', first_run
assert '数据库连接池耗尽' in first_run['results'][0]['message'], first_run

os.kill(int(server_pid), signal.SIGTERM)
time.sleep(0.2)
restart_env = os.environ.copy()
restart_env['LOGLOOM_BOOKMARKS'] = bookmark_store
restart_env['LOGLOOM_SAVED_SEARCHES'] = saved_search_store
with open(restarted_server_log, 'w', encoding='utf-8') as output:
    restarted_server = subprocess.Popen(
        [binary, candidate, api_log, worker_log, '--no-open'],
        cwd=fixture_dir,
        env=restart_env,
        stdout=output,
        stderr=subprocess.STDOUT,
    )
try:
    restarted_url = ''
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        with open(restarted_server_log, encoding='utf-8') as output:
            startup_log = output.read()
        match = re.search(r'http://127\.0\.0\.1:[0-9]+/', startup_log)
        if match:
            restarted_url = match.group(0)
            break
        if restarted_server.poll() is not None:
            raise AssertionError(f'重启后的日志工作台提前退出：\n{startup_log}')
        time.sleep(0.1)
    assert restarted_url, '等待重启后的日志工作台启动超时'

    restarted_bookmarks = json.loads(urllib.request.urlopen(
        restarted_url + 'api/bookmarks', timeout=3,
    ).read().decode())['results']
    assert {(item['source'], item['line_number'], item['note']) for item in restarted_bookmarks} == {
        (api_log, 4, '实时故障线索'), (worker_log, 2, 'worker 延迟线索'),
    }, restarted_bookmarks
    restarted_bookmark = next(item for item in restarted_bookmarks if item['source'] == api_log)
    located_bookmark = json.loads(urllib.request.urlopen(
        restarted_url + 'api/locate?' + urllib.parse.urlencode({
            'source': restarted_bookmark['source'],
            'line_number': restarted_bookmark['line_number'],
        }), timeout=3,
    ).read().decode())['entry']
    expected_raw = open(api_log, encoding='utf-8').read().splitlines()[restarted_bookmark['line_number'] - 1]
    assert (located_bookmark['source'], located_bookmark['line_number'], located_bookmark['raw']) == (
        api_log, 4, expected_raw,
    ), located_bookmark

    restarted_saved = json.loads(urllib.request.urlopen(
        restarted_url + 'api/saved-searches', timeout=3,
    ).read().decode())['results']
    assert len(restarted_saved) == 1 and restarted_saved[0]['id'] == created['id'], restarted_saved
    assert restarted_saved[0]['name'] == '数据库连接池错误', restarted_saved
    restarted_result = json.loads(urllib.request.urlopen(
        urllib.request.Request(
            restarted_url + f"api/saved-searches/{urllib.parse.quote(created['id'], safe='')}/run",
            data=b'', method='POST',
        ), timeout=3,
    ).read().decode())
    assert restarted_result['total'] == 1, restarted_result
    assert restarted_result['results'][0]['line_number'] == 6, restarted_result
    assert '数据库连接池耗尽' in restarted_result['results'][0]['message'], restarted_result

    cli_help = subprocess.check_output([binary, 'saved-searches', '--help'], text=True)
    assert '用法：' in cli_help and 'saved-searches list' in cli_help and 'saved-searches run' in cli_help, cli_help
    cli_list = subprocess.check_output([
        binary, 'saved-searches', 'list', '--json', '--store', saved_search_store,
    ], env=restart_env, text=True)
    listed_searches = json.loads(cli_list)
    assert len(listed_searches) == 1 and listed_searches[0]['id'] == created['id'], listed_searches
    assert listed_searches[0]['name'] == '数据库连接池错误', listed_searches

    cli_result = subprocess.check_output([
        binary, 'saved-searches', 'run', '数据库连接池错误', '--store', saved_search_store,
    ], cwd=fixture_dir, env=restart_env, text=True)
    assert f'{candidate}:6:' in cli_result and '数据库连接池耗尽' in cli_result, cli_result
    if '服务启动完成' in cli_result:
        raise AssertionError(f'CLI 保存搜索错误地保留了非命中日志：\n{cli_result}')
finally:
    restarted_server.terminate()
    try:
        restarted_server.wait(timeout=3)
    except subprocess.TimeoutExpired:
        restarted_server.kill()
        restarted_server.wait(timeout=3)

print('真实程序端到端检查通过：诊断导出筛选 2 条并保留前后文，重开和重复导出一致；123 条日志按 50/50/23 分页且网页资源未内嵌日志全文；常用搜索、实时日志、书签、上下文及日志对比均正常。')
PY
