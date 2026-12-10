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
bookmark_store="$temporary_dir/bookmarks.json"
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

LOGLOOM_BOOKMARKS="$bookmark_store" "$binary" --follow "$api_log" "$worker_log" "$plain_log" --no-open > "$server_log" 2>&1 &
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

python3 - "$base_url" "$api_log" "$worker_log" "$plain_log" "$append_trigger" "$bookmark_store" "$binary" <<'PY'
import json
import re
import subprocess
import sys
import time
import urllib.parse
import urllib.request

base_url, api_log, worker_log, plain_log, append_trigger, bookmark_store, binary = sys.argv[1:]
root = base_url.split('?', 1)[0].rstrip('/')

def request(path, method='GET', body=None):
    encoded = None if body is None else json.dumps(body, ensure_ascii=False).encode()
    headers = {} if encoded is None else {'Content-Type': 'application/json'}
    request = urllib.request.Request(root + path, data=encoded, headers=headers, method=method)
    with urllib.request.urlopen(request, timeout=3) as response:
        return response.read().decode()

def get(path):
    return request(path)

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

# 实时追加的日志同样可收藏并从文件、关键词筛选。CLI 独立进程读取到同一份落盘线索。
request('/api/bookmarks', 'POST', {'id': 6, 'note': '实时故障线索'})
bookmarks = api('/api/bookmarks')['results']
assert len(bookmarks) == 2, bookmarks
live_bookmark = next(item for item in bookmarks if item['line_number'] == 4)
assert live_bookmark['source'] == api_log and live_bookmark['timestamp'], live_bookmark
assert live_bookmark['message'] == '实时故障数据库连接失败', live_bookmark
assert live_bookmark['note'] == '实时故障线索' and live_bookmark['context'], live_bookmark
filtered_bookmarks = api('/api/bookmarks?' + urllib.parse.urlencode({'source': api_log, 'q': '实时故障线索'}))['results']
assert len(filtered_bookmarks) == 1 and filtered_bookmarks[0]['line_number'] == 4, filtered_bookmarks

for bookmark in (ordinary, live_bookmark):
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
assert len(remaining) == 1 and remaining[0]['line_number'] == 4, remaining

html = get('/')
javascript = get('/app.js')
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

print('真实程序端到端检查通过：普通与实时日志书签均持久化了时间、行号、备注和上下文；线索可按来源/关键词筛选，经 locate API 回到原日志，CLI 能读取筛选后的线索，取消收藏生效。')
PY
