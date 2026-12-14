#!/usr/bin/env bash
set -euo pipefail

root_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
target_dir="${CARGO_TARGET_DIR:-$root_dir/target}"
if [[ "$target_dir" != /* ]]; then
  target_dir="$root_dir/$target_dir"
fi
binary="$target_dir/release/logloom"
if [[ -z "${TMPDIR:-}" || ! -d "$TMPDIR" ]]; then
  printf '%s\n' '请先设置指向可写临时目录的 TMPDIR。' >&2
  exit 1
fi
temporary_dir="$(mktemp -d "$TMPDIR/logloom-request-journey.XXXXXX")"
api_log="$temporary_dir/api.jsonl"
worker_log="$temporary_dir/worker.jsonl"
screenshots="$root_dir/docs/request-timeline/screenshots"
run_log="$temporary_dir/smoke.log"

printf '%s\n' \
  '{"timestamp":"2026-12-12T10:00:00Z","level":"INFO","request_id":"journey-request-73","trace_id":"journey-trace-73","msg":"API received journey request"}' \
  '{"timestamp":"2026-12-12T10:00:02Z","level":"ERROR","request_id":"journey-request-73","trace_id":"journey-trace-73","msg":"ERROR_RAW_MARKER original database failure text"}' \
  '{"timestamp":"2026-12-12T10:00:04Z","level":"INFO","request_id":"journey-request-730","trace_id":"journey-trace-730","msg":"NEAR_MATCH_MARKER prefix-like IDs must not match"}' \
  '{"level":"WARN","request_id":"journey-request-73","msg":"UNDATED_EVENT_MARKER timestamp is intentionally absent"}' \
  > "$api_log"

printf '%s\n' \
  '{"timestamp":"2026-12-12T10:00:01Z","level":"INFO","request_id":"journey-request-73","trace_id":"journey-trace-73","msg":"Worker received journey request"}' \
  '{"timestamp":"2026-12-12T10:00:02.500Z","level":"WARN","trace_id":"journey-trace-73","msg":"Trace-only worker event"}' \
  '{"level":"INFO","trace_id":"journey-trace-73","msg":"TRACE_ONLY_MARKER undated trace-only worker event"}' \
  > "$worker_log"

cd "$root_dir"
printf '临时日志与运行记录：%s\n' "$temporary_dir" | tee "$run_log"
printf '截图输出目录：%s\n' "$screenshots" | tee -a "$run_log"
printf '%s\n' '正在构建 release 版 logloom...' | tee -a "$run_log"
cargo build --release --bin logloom 2>&1 | tee -a "$run_log"
if [[ ! -x "$binary" ]]; then
  printf 'release 二进制不存在或不可执行：%s\n' "$binary" | tee -a "$run_log" >&2
  exit 1
fi

mkdir -p "$screenshots"
printf '%s\n' '正在用 Playwright Chromium 验证预载的请求与追踪时间线...' | tee -a "$run_log"
python3 tests/request_timeline_browser.py \
  --binary "$binary" \
  --log "$api_log" \
  --log "$worker_log" \
  --preloaded-journey \
  --screenshot-dir "$screenshots" \
  2>&1 | tee -a "$run_log"

printf '请求时间线冒烟验证通过。日志：%s；截图：%s\n' "$temporary_dir" "$screenshots"
