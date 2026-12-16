#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)
tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-result-context.XXXXXX")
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

cargo build --manifest-path "$repo_root/Cargo.toml"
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
from urllib.parse import urlencode
from urllib.request import urlopen


binary = Path(sys.argv[1]).resolve()
directory = Path(sys.argv[2]).resolve()
api_path = directory / "api.log"
worker_path = directory / "worker.log"
server_log = directory / "server.log"
unavailable_message = "该日志位置已不可用，无法可靠读取上下文。"
timestamp = "2026-12-16T10:11:12Z"


def raw_record(message):
    return json.dumps(
        {"timestamp": timestamp, "level": "INFO", "message": message},
        ensure_ascii=False,
        separators=(",", ":"),
    )


api_initial = [
    raw_record("ctx-api-first"),
    raw_record("ctx-api-middle"),
    raw_record("ctx-api-last"),
]
worker_initial = [
    raw_record("ctx-worker-first"),
    raw_record("ctx-worker-middle"),
    raw_record("ctx-worker-last"),
]
api_path.write_text("\n".join(api_initial) + "\n", encoding="utf-8")
worker_path.write_text("\n".join(worker_initial) + "\n", encoding="utf-8")

environment = os.environ.copy()
environment["LOGLOOM_BOOKMARKS"] = str(directory / "bookmarks.json")
environment["LOGLOOM_SAVED_SEARCHES"] = str(directory / "saved-searches.json")
process = None


def stop_server():
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=4)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=4)


def request_json(base_url, endpoint, parameters=None):
    query = urlencode(parameters or {})
    url = f"{base_url}{endpoint}" + (f"?{query}" if query else "")
    with urlopen(url, timeout=4) as response:
        if response.status != 200:
            raise AssertionError(f"{endpoint} returned HTTP {response.status}")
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


def find_result(base_url, marker):
    response = request_json(base_url, "/api/search", {"q": marker, "limit": 100})
    matches = [row for row in response["results"] if marker in row.get("raw", "")]
    if len(matches) != 1:
        raise AssertionError(f"expected one result for {marker!r}, got {matches!r}")
    return matches[0]


def context_for(base_url, marker, before, after):
    result = find_result(base_url, marker)
    response = request_json(
        base_url,
        "/api/context",
        {"id": result["id"], "before": before, "after": after},
    )
    if "available" in response and response["available"] is False:
        raise AssertionError(f"context for {marker!r} was unavailable: {response!r}")
    return result, response["results"]


def assert_context(rows, expected_source, expected_raw, expected_line_numbers, label):
    actual_raw = [row["raw"] for row in rows]
    if actual_raw != expected_raw:
        raise AssertionError(f"{label}: unexpected context rows: {actual_raw!r}")
    actual_sources = [row["source"] for row in rows]
    if any(source != str(expected_source) for source in actual_sources):
        raise AssertionError(f"{label}: context crossed source boundary: {actual_sources!r}")
    actual_lines = [row["line_number"] for row in rows]
    if actual_lines != expected_line_numbers:
        raise AssertionError(
            f"{label}: original line numbers {actual_lines!r}, expected {expected_line_numbers!r}"
        )


def assert_unavailable(base_url, entry_id, label):
    response = request_json(
        base_url,
        "/api/context",
        {"id": entry_id, "before": 5, "after": 5},
    )
    expected = {"results": [], "available": False, "message": unavailable_message}
    if response != expected:
        raise AssertionError(f"{label}: expected clear unavailable-context response {expected!r}, got {response!r}")


def assert_source_line_unavailable(base_url, source, line_number, label):
    response = request_json(
        base_url,
        "/api/context",
        {"source": source, "line_number": line_number, "before": 5, "after": 5},
    )
    expected = {"results": [], "available": False, "message": unavailable_message}
    if response != expected:
        raise AssertionError(f"{label}: expected clear unavailable-context response {expected!r}, got {response!r}")


try:
    with server_log.open("w", encoding="utf-8") as output:
        process = subprocess.Popen(
            [str(binary), str(api_path), str(worker_path), "--follow", "--no-open"],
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

    base_url = wait_until("the real Logloom HTTP server to start", server_started)

    first_result, first_rows = context_for(base_url, "ctx-api-first", 10, 10)
    if first_result["source"] != str(api_path):
        raise AssertionError(f"first-line result came from the wrong file: {first_result!r}")
    assert_context(
        first_rows,
        api_path,
        api_initial,
        [1, 2, 3],
        "first-line context with equal timestamps across files",
    )

    last_result, last_rows = context_for(base_url, "ctx-worker-last", 10, 10)
    if last_result["source"] != str(worker_path):
        raise AssertionError(f"last-line result came from the wrong file: {last_result!r}")
    assert_context(
        last_rows,
        worker_path,
        worker_initial,
        [1, 2, 3],
        "last-line context with equal timestamps across files",
    )

    old_api_id = first_result["id"]
    last_existing_id = max(row["id"] for row in last_rows)
    appended_raw = raw_record("ctx-api-appended-while-following")
    with api_path.open("a", encoding="utf-8") as output:
        output.write(appended_raw + "\n")

    def appended_result():
        tail = request_json(base_url, "/api/tail", {"after": last_existing_id})
        matches = [row for row in tail["results"] if row.get("raw") == appended_raw]
        return matches[0] if matches else None

    appended = wait_until("the appended row to enter the follow index", appended_result)
    if appended["source"] != str(api_path) or appended["line_number"] != 4:
        raise AssertionError(f"followed row lost its original source or line number: {appended!r}")
    appended_context = request_json(
        base_url,
        "/api/context",
        {"id": appended["id"], "before": 1, "after": 0},
    )
    assert_context(
        appended_context["results"],
        api_path,
        [api_initial[-1], appended_raw],
        [3, 4],
        "context after append while following",
    )

    replacement_raw = [
        raw_record("ctx-api-replacement-first"),
        raw_record("ctx-api-replacement-middle"),
        raw_record("ctx-api-replacement-last"),
    ]
    replacement_path = directory / "api.replacement.log"
    replacement_path.write_text("\n".join(replacement_raw) + "\n", encoding="utf-8")
    archived_path = directory / "api.previous-generation.log"
    os.replace(api_path, archived_path)
    os.replace(replacement_path, api_path)

    def replacement_rows():
        tail = request_json(base_url, "/api/tail", {"after": appended["id"]})
        matches = [
            row for row in tail["results"]
            if row.get("raw") in replacement_raw and row.get("source") == str(api_path)
        ]
        return matches if len(matches) == len(replacement_raw) else None

    replaced = wait_until("replacement-generation rows to enter the follow index", replacement_rows)
    assert_unavailable(base_url, old_api_id, "replaced original row")
    assert_source_line_unavailable(
        base_url,
        str(api_path),
        1,
        "ambiguous source and line reused after replacement",
    )
    replacement_result = find_result(base_url, "ctx-api-replacement-last")
    replacement_context = request_json(
        base_url,
        "/api/context",
        {"id": replacement_result["id"], "before": 10, "after": 10},
    )
    if "available" in replacement_context and replacement_context["available"] is False:
        raise AssertionError(f"new replacement context was incorrectly unavailable: {replacement_context!r}")
    replacement_context_rows = replacement_context["results"]
    if [row["raw"] for row in replacement_context_rows] != replacement_raw:
        raise AssertionError(
            "replacement context included rows outside its file generation: "
            f"{[row['raw'] for row in replacement_context_rows]!r}"
        )
    if any(row["source"] != str(api_path) for row in replacement_context_rows):
        raise AssertionError(f"replacement context crossed source boundary: {replacement_context_rows!r}")

    truncated_raw = raw_record("ctx-api-truncated-generation")
    api_path.write_text(truncated_raw + "\n", encoding="utf-8")

    def truncated_row():
        tail = request_json(base_url, "/api/tail", {"after": replaced[-1]["id"]})
        matches = [row for row in tail["results"] if row.get("raw") == truncated_raw]
        return matches[0] if matches else None

    truncated = wait_until("the truncated-generation row to enter the follow index", truncated_row)
    assert_unavailable(base_url, replacement_result["id"], "row invalidated by truncation")
    truncated_context = request_json(
        base_url,
        "/api/context",
        {"id": truncated["id"], "before": 10, "after": 10},
    )
    if "available" in truncated_context and truncated_context["available"] is False:
        raise AssertionError(f"new truncated-generation context was incorrectly unavailable: {truncated_context!r}")
    truncated_rows = truncated_context["results"]
    if [row["raw"] for row in truncated_rows] != [truncated_raw]:
        raise AssertionError(
            "truncated context included rows outside its file generation: "
            f"{[row['raw'] for row in truncated_rows]!r}"
        )
    if any(row["source"] != str(api_path) for row in truncated_rows):
        raise AssertionError(f"truncated context crossed source boundary: {truncated_rows!r}")

    print("Result context HTTP smoke test passed.")
finally:
    stop_server()
PY
