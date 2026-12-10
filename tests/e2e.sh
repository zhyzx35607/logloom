#!/usr/bin/env bash
set -euo pipefail

target_dir="${CARGO_TARGET_DIR:-target}"
binary="${1:-$target_dir/debug/logloom}"
if [[ ! -x "$binary" ]]; then
  cargo build --quiet --bin logloom
  [[ $# -gt 0 ]] || binary="$target_dir/debug/logloom"
fi
binary="$(cd "$(dirname "$binary")" && pwd)/$(basename "$binary")"

temporary_dir="$(mktemp -d "$PWD/.logloom-e2e.XXXXXX")"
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
server_log="$temporary_dir/server.log"
append_trigger="$temporary_dir/append.trigger"
printf '%s\n' \
  '{"timestamp":"2026-12-10T09:00:00Z","level":"info","msg":"api 启动","service":"api"}' \
  '{"timestamp":"2026-12-10T10:00:00Z","level":"error","msg":"数据库连接失败","service":"api"}' > "$api_log"
printf '%s\n' '{"timestamp":"2026-12-11T10:00:00Z","level":"warn","msg":"缓存刷新","service":"worker"}' > "$worker_log"
printf '%s\n' '[2026-12-10T11:00:00Z] INFO 普通日志时间戳识别' > "$plain_log"

# 核实原有一次性读取、JSON 字段筛选和文本行时间戳识别仍然可用。
check="$("$binary" "$api_log" --check 2>&1)"
grep -Fq '读取 2 条日志' <<< "$check"
grep -Fq '数据库连接失败' <<< "$check"
grep -Fq '筛选' <<< "$check"

"$binary" --follow "$api_log" "$worker_log" "$plain_log" --no-open > "$server_log" 2>&1 &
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
    (api_log, {"level": "INFO", "msg": "实时关键字 api 已就绪", "service": "api"}),
    (worker_log, {"level": "WARN", "msg": "实时关键字 worker 延迟", "service": "worker"}),
    (api_log, {"level": "ERROR", "msg": "实时故障数据库连接失败", "service": "api"}),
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

python3 - "$base_url" "$api_log" "$worker_log" "$plain_log" "$append_trigger" <<'PY'
import json
import re
import sys
import time
import urllib.parse
import urllib.request

base_url, api_log, worker_log, plain_log, append_trigger = sys.argv[1:]
root = base_url.split('?', 1)[0].rstrip('/')

def get(path):
    with urllib.request.urlopen(root + path, timeout=3) as response:
        return response.read().decode()

def api(path):
    return json.loads(get(path))

meta = api('/api/meta')
assert meta['count'] == 4 and len(meta['sources']) == 3, meta
initial_sources = {source['name']: source['count'] for source in meta['sources']}
assert initial_sources == {api_log: 2, worker_log: 1, plain_log: 1}, initial_sources

params = urllib.parse.urlencode({
    'q': '数据库连接失败', 'level': 'error', 'field': 'service', 'value': 'api',
})
filtered = api('/api/search?' + params)
assert filtered['total'] == 1 and filtered['results'][0]['message'] == '数据库连接失败', filtered
date_filter = urllib.parse.urlencode({'to': '2026-12-10'})
assert api('/api/search?' + date_filter)['total'] == 3
context = api('/api/context?id=1&before=1&after=1')['results']
assert [entry['id'] for entry in context] == [0, 1, 2], context
plain = api('/api/search?q=' + urllib.parse.quote('普通日志时间戳识别'))
assert plain['total'] == 1 and plain['results'][0]['timestamp'] == '2026-12-10T11:00:00Z', plain

with open(append_trigger, 'w', encoding='utf-8'):
    pass
deadline = time.monotonic() + 8
live = []
while time.monotonic() < deadline:
    live = api('/api/tail?after=3')['results']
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
assert updated_meta['count'] == 7 and updated_sources == {api_log: 4, worker_log: 2, plain_log: 1}, updated_meta

html = get('/')
javascript = get('/app.js')
for control in ('id="source-filter"', 'id="tail-pause-button"', 'id="follow-latest"', 'id="tail-new-count"'):
    assert control in html, f'网页缺少控件：{control}'
for behavior in ('toggleTailPause', 'tailPending', 'appendTailEntries', 'scrollToLatest', 'startFollowing'):
    assert behavior in javascript, f'网页缺少实时追踪逻辑：{behavior}'
assert re.search(
    r"const startFollowing = new URLSearchParams\(window\.location\.search\)\.get\('follow'\) === '1';",
    javascript,
), '网页没有从 ?follow=1 读取 CLI 自动跟随参数'
assert re.search(
    r"await search\(\);\s*if \(startFollowing\) \{\s*elements\.followLatest\.checked = true;\s*toggleTail\(\);",
    javascript,
), '网页初始化后没有自动勾选跟随最新并启动实时追踪'

print('真实程序端到端检查通过：来源计数、JSON 字段、日期范围、上下文和普通文本解析可用；后台追加 INFO/WARN/ERROR 被实时索引并可按关键词、级别、来源筛选，CLI 自动跟随和暂停/计数/跟随最新界面已验证。')
PY
