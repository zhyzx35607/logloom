#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-bookmarks.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

if ! command -v cargo >/dev/null 2>&1; then
    printf 'cargo is required to build Logloom for this smoke test.\n' >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf 'python3 is required to exercise the Logloom HTTP API.\n' >&2
    exit 1
fi

target_dir=${CARGO_TARGET_DIR:-target}
if [[ $target_dir != /* ]]; then
    target_dir="$repo_root/$target_dir"
fi

logloom_bin="$target_dir/release/logloom"
if [[ ! -x $logloom_bin ]]; then
    cargo build --manifest-path "$repo_root/Cargo.toml" --target-dir "$target_dir"
    logloom_bin="$target_dir/debug/logloom"
fi
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom build did not produce an executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

python3 - "$logloom_bin" "$tmp_dir" <<'PY'
import hashlib
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path
from urllib.error import URLError
from urllib.parse import urlencode
from urllib.request import Request, urlopen


binary = Path(sys.argv[1]).resolve()
directory = Path(sys.argv[2]).resolve()
log_path = directory / "application.log"
store_path = directory / "bookmarks.json"
export_path = directory / "bookmarks-export.json"
server_log = directory / "server.log"
marker = "log-bookmark-smoke-token"
message = f"{marker} database connection failed"
raw = json.dumps(
    {"timestamp": "2026-12-16T10:11:12Z", "level": "ERROR", "message": message},
    ensure_ascii=False,
    separators=(",", ":"),
)
log_path.write_text(
    "\n".join(
        [
            json.dumps({"timestamp": "2026-12-16T10:11:11Z", "level": "INFO", "message": "startup"}),
            raw,
            json.dumps({"timestamp": "2026-12-16T10:11:13Z", "level": "INFO", "message": "ready"}),
        ]
    )
    + "\n",
    encoding="utf-8",
)
source_digest = hashlib.sha256(log_path.read_bytes()).hexdigest()
environment = os.environ.copy()
environment["LOGLOOM_BOOKMARKS"] = str(store_path)


def request_json(base_url, endpoint, method="GET", parameters=None, body=None):
    query = urlencode(parameters or {})
    url = f"{base_url}{endpoint}" + (f"?{query}" if query else "")
    data = None if body is None else json.dumps(body).encode("utf-8")
    headers = {"Content-Type": "application/json"} if data is not None else {}
    request = Request(url, data=data, headers=headers, method=method)
    with urlopen(request, timeout=4) as response:
        if response.status != 200:
            raise AssertionError(f"{method} {endpoint} returned HTTP {response.status}")
        return json.loads(response.read().decode("utf-8"))


def wait_until(description, predicate, seconds=15):
    deadline = time.monotonic() + seconds
    last_error = None
    while time.monotonic() < deadline:
        try:
            result = predicate()
            if result:
                return result
        except (AssertionError, URLError, TimeoutError, OSError) as error:
            last_error = error
        time.sleep(0.1)
    detail = f" Last error: {last_error}" if last_error else ""
    raise AssertionError(f"timed out waiting for {description}.{detail}")


def start_server():
    output = server_log.open("w", encoding="utf-8")
    process = subprocess.Popen(
        [str(binary), str(log_path), "--no-open"],
        cwd=directory,
        env=environment,
        stdout=output,
        stderr=subprocess.STDOUT,
        text=True,
    )

    def server_started():
        if process.poll() is not None:
            raise AssertionError(
                f"Logloom exited with status {process.returncode}:\n"
                f"{server_log.read_text(encoding='utf-8', errors='replace')}"
            )
        startup = server_log.read_text(encoding="utf-8", errors="replace")
        match = re.search(r"http://127\.0\.0\.1:\d+/?", startup)
        return match.group(0).rstrip("/") if match else None

    try:
        base_url = wait_until("the real Logloom HTTP server to start", server_started)
    except Exception:
        stop_server(process, output)
        raise
    return process, output, base_url


def stop_server(process, output):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=4)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=4)
    output.close()


def run_cli(*arguments):
    completed = subprocess.run(
        [str(binary), *arguments],
        cwd=directory,
        env=environment,
        capture_output=True,
        text=True,
    )
    if completed.returncode != 0:
        raise AssertionError(
            f"Logloom {' '.join(arguments)} failed with status {completed.returncode}:\n"
            f"{completed.stdout}{completed.stderr}"
        )
    return completed.stdout


process = None
output = None
try:
    process, output, base_url = start_server()
    search = request_json(base_url, "/api/search", parameters={"q": marker, "limit": 100})
    matches = [entry for entry in search["results"] if marker in entry.get("raw", "")]
    if len(matches) != 1:
        raise AssertionError(f"expected one real log hit, got {matches!r}")
    hit = matches[0]
    if hit["source"] != str(log_path) or hit["line_number"] != 2 or hit["raw"] != raw:
        raise AssertionError(f"search returned the wrong source log entry: {hit!r}")

    note = "verify the failed connection before release"
    saved = request_json(
        base_url,
        "/api/bookmarks",
        method="POST",
        body={"id": hit["id"], "note": note},
    )["bookmark"]
    if (saved["source"], saved["line_number"], saved["raw"], saved["note"]) != (
        str(log_path),
        2,
        raw,
        note,
    ):
        raise AssertionError(f"bookmark did not preserve the real search hit: {saved!r}")

    stop_server(process, output)
    process = None
    output = None

    process, output, base_url = start_server()
    reloaded = request_json(base_url, "/api/bookmarks")
    if reloaded["total"] != 1 or len(reloaded["results"]) != 1:
        raise AssertionError(f"server restart did not reload the saved bookmark: {reloaded!r}")
    bookmark = reloaded["results"][0]
    if (bookmark["source"], bookmark["line_number"], bookmark["raw"], bookmark["note"]) != (
        str(log_path),
        2,
        raw,
        note,
    ):
        raise AssertionError(f"reloaded bookmark lost its source, line, or contents: {bookmark!r}")
    stop_server(process, output)
    process = None
    output = None

    export_message = run_cli(
        "bookmarks",
        "--store",
        str(store_path),
        "--file",
        str(log_path),
        "--output",
        str(export_path),
    )
    if "书签已导出（1 条）" not in export_message:
        raise AssertionError(f"CLI did not report one exported bookmark: {export_message!r}")
    exported = json.loads(export_path.read_text(encoding="utf-8"))
    if len(exported) != 1:
        raise AssertionError(f"checklist export should contain one bookmark: {exported!r}")
    item = exported[0]
    if (item["source"], item["line_number"], item["message"], item["raw"], item["note"]) != (
        str(log_path),
        2,
        message,
        raw,
        note,
    ):
        raise AssertionError(f"checklist export omitted source, line, or log contents: {item!r}")
    if hashlib.sha256(log_path.read_bytes()).hexdigest() != source_digest:
        raise AssertionError("bookmarking or export modified the source log")
finally:
    if process is not None and output is not None:
        stop_server(process, output)

print("Log-bookmark smoke test passed.")
PY
