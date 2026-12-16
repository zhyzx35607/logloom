#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"

if [[ -n ${LOGLOOM_BIN:-} ]]; then
  binary="$LOGLOOM_BIN"
else
  target_dir="${CARGO_TARGET_DIR:-$repo_root/target}"
  if [[ "$target_dir" != /* ]]; then
    target_dir="$repo_root/$target_dir"
  fi
  binary="$target_dir/release/logloom"
fi

if [[ ! -x "$binary" ]]; then
  needs_build=1
else
  newer_source="$(find "$repo_root/src" "$repo_root/web" \
    "$repo_root/Cargo.toml" "$repo_root/Cargo.lock" \
    -type f -newer "$binary" -print -quit)"
  [[ -n "$newer_source" ]] && needs_build=1 || needs_build=0
fi

if [[ "${needs_build:-0}" == 1 ]]; then
  echo "Building release binary..."
  cargo build --release --bin logloom --manifest-path "$repo_root/Cargo.toml"
fi

if [[ ! -x "$binary" ]]; then
  echo "Logloom binary is not executable: $binary" >&2
  exit 1
fi

temporary_dir="$(mktemp -d "${TMPDIR:-/tmp}/logloom-time-spike.XXXXXX")"
server_pid=""

cleanup() {
  if [[ -n "$server_pid" ]]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  rm -rf "$temporary_dir"
}
trap cleanup EXIT INT TERM

fixture="$temporary_dir/time-spike.jsonl"
server_log="$temporary_dir/server.log"
cat >"$fixture" <<'EOF'
{"timestamp":"2026-12-14T10:00:01Z","level":"ERROR","message":"TIME_SPIKE_MARKER database failure one"}
{"timestamp":"2026-12-14T10:00:05Z","level":"ERROR","message":"TIME_SPIKE_MARKER database failure two"}
{"timestamp":"2026-12-14T10:00:45Z","level":"ERROR","message":"TIME_SPIKE_MARKER database failure three"}
{"timestamp":"2026-12-14T10:01:01Z","level":"INFO","message":"TIME_SPIKE_MARKER recovery started"}
{"timestamp":"2026-12-14T16:30:00Z","level":"WARN","message":"later warning outside the spike"}
{"timestamp":"not-a-timestamp","level":"INFO","message":"INVALID_TIMESTAMP_ROW"}
{"level":"INFO","message":"MISSING_TIMESTAMP_ROW"}
EOF

LOGLOOM_BOOKMARKS="$temporary_dir/bookmarks.json" \
LOGLOOM_SAVED_SEARCHES="$temporary_dir/saved-searches.json" \
  "$binary" "$fixture" --no-open >"$server_log" 2>&1 &
server_pid=$!

base_url=""
for _ in $(seq 1 300); do
  base_url="$(sed -nE 's/.*(http:\/\/127\.0\.0\.1:[0-9]+).*/\1/p' "$server_log" | head -n 1 || true)"
  if [[ -n "$base_url" ]]; then
    break
  fi
  if ! kill -0 "$server_pid" 2>/dev/null; then
    cat "$server_log" >&2
    echo "Logloom exited before the smoke server became ready." >&2
    exit 1
  fi
  sleep 0.1
done

if [[ -z "$base_url" ]]; then
  cat "$server_log" >&2
  echo "Timed out waiting for the Logloom smoke server." >&2
  exit 1
fi

python3 - "$base_url" <<'PY'
import json
import sys
from urllib.request import urlopen

from playwright.sync_api import expect, sync_playwright

base_url = sys.argv[1]


def api(path):
    with urlopen(f"{base_url}{path}", timeout=10) as response:
        return json.loads(response.read().decode("utf-8"))


def require(condition, message):
    if not condition:
        raise AssertionError(message)


timeline = api("/api/timeline?granularity=minute")
require(timeline["timestamped_count"] == 5, f"unexpected timestamped count: {timeline}")
require(timeline["untimestamped_count"] == 2, f"unexpected untimestamped count: {timeline}")
require(sum(bucket["count"] for bucket in timeline["buckets"]) == 5, "minute buckets lost timestamped rows")
spike_buckets = [bucket for bucket in timeline["buckets"] if bucket["errors"] == 3]
require(len(spike_buckets) == 1, f"expected one minute bucket with three errors: {spike_buckets}")
require(spike_buckets[0]["count"] == 3, f"unexpected spike bucket volume: {spike_buckets[0]}")

insights = api("/api/level-insights?buckets=2")
require(insights["total"] == 7, f"unexpected insights total: {insights}")
require(bool(insights["peaks"]), "level insights did not return peaks")
peak = insights["peaks"][0]
require(peak["count"] == 4, f"expected the leading peak to contain four rows: {peak}")
require(peak["peak_level"] == "ERROR", f"expected ERROR to dominate the leading peak: {peak}")
require(peak["levels"].get("ERROR") == 3, f"expected three errors in leading peak: {peak}")
require(peak["levels"].get("INFO") == 1, f"expected one info row in leading peak: {peak}")
print("API checks passed: minute volume, untimestamped rows, and ranked level peak.")

page_errors = []
server_errors = []
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
    try:
        page = browser.new_page(viewport={"width": 1440, "height": 1100})
        page.set_default_timeout(15_000)
        page.on("pageerror", lambda error: page_errors.append(str(error)))
        page.on(
            "response",
            lambda response: server_errors.append(f"{response.status} {response.url}")
            if response.status >= 500
            else None,
        )
        page.goto(base_url, wait_until="domcontentloaded")
        expect(page.locator("#result-count")).to_have_text("7")
        expect(page.locator(".level-peak-card").first).to_contain_text("4")

        page.locator(".level-peak-card").first.click()
        expect(page.locator("#result-count")).to_have_text("3")
        expect(page.locator("#level-filter")).to_have_value("ERROR")

        page.locator("#reset-button").click()
        expect(page.locator("#result-count")).to_have_text("7")
        query = page.locator("#query-input")
        query.fill("TIME_SPIKE_MARKER")
        expect(page.locator("#result-count")).to_have_text("4")

        page.locator(".timeline-bucket").first.click()
        expect(page.locator("#result-count")).to_have_text("3")
        expect(query).to_have_value("TIME_SPIKE_MARKER")
        page.locator("#timeline-reset").click()
        expect(page.locator("#result-count")).to_have_text("4")
        expect(query).to_have_value("TIME_SPIKE_MARKER")

        query.fill("")
        expect(page.locator("#result-count")).to_have_text("7")
        untimestamped = page.locator("#timeline-untimestamped")
        expect(untimestamped).to_be_enabled()
        untimestamped.click()
        expect(page.locator("#result-count")).to_have_text("2")
        messages = page.locator(".log-card .log-message").all_text_contents()
        require(
            any("INVALID_TIMESTAMP_ROW" in message for message in messages)
            and any("MISSING_TIMESTAMP_ROW" in message for message in messages),
            f"untimestamped view did not show both fixture rows: {messages}",
        )
        require(not page_errors, f"browser raised JavaScript errors: {page_errors}")
        require(not server_errors, f"server returned errors: {server_errors}")
    finally:
        browser.close()

print("Browser checks passed: peak navigation, composed filters, and untimestamped rows.")
PY
