#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-saved-filter-replay.XXXXXX")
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

cargo build --manifest-path "$repo_root/Cargo.toml" --target-dir "$target_dir"
logloom_bin="$target_dir/debug/logloom"
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom build did not produce an executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

python3 - "$logloom_bin" "$tmp_dir" <<'PY'
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path
from urllib.error import URLError
from urllib.parse import urlencode, quote
from urllib.request import Request, urlopen


binary = Path(sys.argv[1]).resolve()
directory = Path(sys.argv[2]).resolve()
log_path = directory / "application.log"
server_log = directory / "server.log"
saved_store = directory / "saved-searches.json"
environment = os.environ.copy()
environment["LOGLOOM_BOOKMARKS"] = str(directory / "bookmarks.json")
environment["LOGLOOM_SAVED_SEARCHES"] = str(saved_store)
timestamp = "2026-12-16T10:11:12Z"
search_name = "常用回放搜索"
search_query = "saved-filter-replay-token"
empty_search_name = "无结果搜索"


def raw_record(level, message):
    return json.dumps(
        {"timestamp": timestamp, "level": level, "message": message},
        ensure_ascii=False,
        separators=(",", ":"),
    )


def write_records(records):
    log_path.write_text("\n".join(records) + "\n", encoding="utf-8")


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
        match = re.search(r"http://127\.0\.0\.1:\d+/", startup)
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


def assert_result_rows(response, expected_lines, label):
    if response["total"] != len(expected_lines):
        raise AssertionError(f"{label}: expected {len(expected_lines)} results, got {response!r}")
    actual_lines = [row["line_number"] for row in response["results"]]
    if actual_lines != expected_lines:
        raise AssertionError(f"{label}: expected lines {expected_lines!r}, got {actual_lines!r}")
    if any(row["source"] != str(log_path) for row in response["results"]):
        raise AssertionError(f"{label}: replay returned a result from the wrong file: {response!r}")


initial_records = [
    raw_record("ERROR", f"{search_query} initial failure"),
    raw_record("INFO", f"{search_query} informational record"),
    raw_record("ERROR", "unrelated failure"),
]
write_records(initial_records)

process = None
output = None
try:
    run_cli(
        "saved-searches",
        "save",
        search_name,
        "--query",
        search_query,
        "--level",
        "ERROR",
        "--source",
        str(log_path),
    )
    run_cli(
        "saved-searches",
        "save",
        empty_search_name,
        "--query",
        "absent-saved-filter-token",
        "--level",
        "ERROR",
        "--source",
        str(log_path),
    )
    empty_run_output = run_cli("saved-searches", "run", empty_search_name)
    if "命中 0 条日志" not in empty_run_output:
        raise AssertionError(f"CLI replay did not report an empty result:\n{empty_run_output}")
    run_cli("saved-searches", "delete", empty_search_name)

    saved_searches = json.loads(run_cli("saved-searches", "list", "--json"))
    if len(saved_searches) != 1 or saved_searches[0]["name"] != search_name:
        raise AssertionError(f"CLI save/delete left unexpected searches: {saved_searches!r}")
    saved = saved_searches[0]
    if saved["source"] != str(log_path) or saved["query"] != search_query:
        raise AssertionError(f"saved search did not retain its filter: {saved!r}")

    initial_cli_output = run_cli("saved-searches", "run", search_name)
    if "命中 1 条日志" not in initial_cli_output or f"{log_path}:1:" not in initial_cli_output:
        raise AssertionError(f"initial CLI replay did not find the expected line:\n{initial_cli_output}")

    process, output, base_url = start_server()
    api_saved_searches = request_json(base_url, "/api/saved-searches")["results"]
    if [item["id"] for item in api_saved_searches] != [saved["id"]]:
        raise AssertionError(f"API did not load the CLI-saved search: {api_saved_searches!r}")

    initial_run = request_json(
        base_url,
        f"/api/saved-searches/{quote(saved['id'], safe='')}/run",
        method="POST",
    )
    assert_result_rows(initial_run, [1], "initial saved-search API replay")
    if initial_run["results"][0]["level"].lower() != "error":
        raise AssertionError(f"initial replay ignored the saved level: {initial_run!r}")

    stop_server(process, output)
    process = None
    output = None

    updated_records = [
        raw_record("INFO", "replay-before-context"),
        raw_record("ERROR", f"{search_query} updated failure one"),
        raw_record("INFO", "replay-between-matches"),
        raw_record("ERROR", f"{search_query} updated failure two"),
        raw_record("INFO", "replay-after-context"),
    ]
    write_records(updated_records)

    listed = json.loads(run_cli("saved-searches", "list", "--json"))
    if len(listed) != 1 or listed[0]["id"] != saved["id"]:
        raise AssertionError(f"saved-search CLI did not load the persisted search: {listed!r}")
    if listed[0]["query"] != search_query or listed[0]["level"] != "ERROR":
        raise AssertionError(f"saved-search CLI lost persisted filter conditions: {listed!r}")

    cli_output = run_cli("saved-searches", "run", search_name)
    if f"命中 2 条日志" not in cli_output:
        raise AssertionError(f"CLI replay did not report two updated matches:\n{cli_output}")
    for line_number in (2, 4):
        if f"{log_path}:{line_number}:" not in cli_output:
            raise AssertionError(f"CLI replay omitted updated match line {line_number}:\n{cli_output}")
    if "updated failure one" not in cli_output or "updated failure two" not in cli_output:
        raise AssertionError(f"CLI replay returned stale or incomplete log contents:\n{cli_output}")

    context_output = run_cli(
        "context",
        "--file",
        str(log_path),
        "--line",
        "2",
        "--before",
        "1",
        "--after",
        "1",
    )
    for expected in (
        f"{log_path}:1:",
        f"{log_path}:2:",
        f"{log_path}:3:",
        "replay-before-context",
        "updated failure one",
        "replay-between-matches",
    ):
        if expected not in context_output:
            raise AssertionError(f"CLI context omitted {expected!r}:\n{context_output}")

    process, output, base_url = start_server()
    persisted = request_json(base_url, "/api/saved-searches")["results"]
    if [item["id"] for item in persisted] != [saved["id"]]:
        raise AssertionError(f"saved search did not persist across server restart: {persisted!r}")
    restarted_run = request_json(
        base_url,
        f"/api/saved-searches/{quote(saved['id'], safe='')}/run",
        method="POST",
    )
    assert_result_rows(restarted_run, [2, 4], "restarted saved-search API replay")

    deleted = request_json(
        base_url,
        f"/api/saved-searches/{quote(saved['id'], safe='')}",
        method="DELETE",
    )
    if deleted != {"deleted": True}:
        raise AssertionError(f"saved search deletion failed after replay: {deleted!r}")
    if request_json(base_url, "/api/saved-searches")["results"]:
        raise AssertionError("deleted saved search remained in the API list")
    stop_server(process, output)
    process = None
    output = None
    if json.loads(run_cli("saved-searches", "list", "--json")):
        raise AssertionError("deleted saved search remained in the persisted CLI store")
finally:
    if process is not None and output is not None:
        stop_server(process, output)

print("Saved-filter replay smoke test passed.")
PY
