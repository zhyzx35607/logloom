#!/usr/bin/env bash
set -euo pipefail

binary="${1:-target/release/logloom}"
if [[ ! -x "$binary" ]]; then
  printf '找不到可执行文件：%s\n' "$binary" >&2
  exit 1
fi

temporary_dir="$(mktemp -d "$PWD/.logloom-e2e.XXXXXX")"
trap 'rm -rf "$temporary_dir"' EXIT
fixture="$temporary_dir/smoke.jsonl"
plain_fixture="$temporary_dir/plain.log"
server_log="$temporary_dir/server.log"

printf '{"timestamp":"2026-12-10T09:00:00Z","level":"info","msg":"启动","service":"api"}\n{"timestamp":"2026-12-10T10:00:00Z","level":"error","msg":"数据库连接失败","service":"api"}\n{"timestamp":"2026-12-11T10:00:00Z","level":"warn","msg":"缓存刷新","service":"worker"}\n' > "$fixture"
printf '[2026-12-10T11:00:00Z] INFO 普通日志时间戳识别\n' > "$plain_fixture"
output="$("$binary" "$fixture" --no-open --check 2>&1)"
printf '%s\n' "$output"

grep -Fq '读取 3 条日志' <<< "$output"
grep -Fq '数据库连接失败' <<< "$output"
grep -Fq '索引' <<< "$output"
grep -Fq '搜索' <<< "$output"
grep -Fq '筛选' <<< "$output"

"$binary" "$fixture" "$fixture" "$plain_fixture" --no-open > "$server_log" 2>&1 &
server_pid=$!
trap 'kill "$server_pid" 2>/dev/null || true; wait "$server_pid" 2>/dev/null || true; rm -rf "$temporary_dir"' EXIT

base_url=''
for _ in $(seq 1 100); do
  base_url="$(grep -m1 -o 'http://127\.0\.0\.1:[0-9]*/' "$server_log" || true)"
  if [[ -n "$base_url" ]]; then
    break
  fi
  if ! kill -0 "$server_pid" 2>/dev/null; then
    cat "$server_log" >&2
    exit 1
  fi
  sleep 0.1
done
if [[ -z "$base_url" ]]; then
  cat "$server_log" >&2
  printf '等待日志工作台启动超时\n' >&2
  exit 1
fi

python3 - "$base_url" "$fixture" <<'PY'
import json
import sys
import time
import urllib.parse
import urllib.request

base_url, fixture = sys.argv[1:]


def get(path):
    with urllib.request.urlopen(base_url.rstrip('/') + path, timeout=2) as response:
        return response.read()


def api(path):
    return json.loads(get(path))


meta = api('/api/meta')
assert meta['count'] == 4, meta
assert len(meta['sources']) == 2, meta
assert sorted(source['count'] for source in meta['sources']) == [1, 3], meta

params = urllib.parse.urlencode({
    'q': '数据库连接失败',
    'level': 'error',
    'field': 'service',
    'value': 'api',
})
search = api('/api/search?' + params)
assert search['total'] == 1, search
assert search['results'][0]['message'] == '数据库连接失败', search

date_filter = urllib.parse.urlencode({'to': '2026-12-10'})
assert api('/api/search?' + date_filter)['total'] == 3

context = api('/api/context?id=1&before=1&after=1')['results']
assert [entry['id'] for entry in context] == [0, 1, 2], context

with open(fixture, 'a', encoding='utf-8') as log_file:
    log_file.write('{"timestamp":"2026-12-11T11:00:00Z","level":"error","msg":"实时追加"}\n')

for _ in range(30):
    tail = api('/api/tail?after=3')['results']
    if tail:
        break
    time.sleep(0.1)
assert len(tail) == 1 and tail[0]['message'] == '实时追加', tail

plain = api('/api/search?q=' + urllib.parse.quote('普通日志时间戳识别'))
assert plain['total'] == 1, plain
assert plain['results'][0]['timestamp'] == '2026-12-10T11:00:00Z', plain

print('HTTP 端到端检查通过：来源计数、搜索筛选、日期范围、上下文、普通日志解析和实时跟随正常。')
PY
