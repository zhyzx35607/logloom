#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (($# > 1)); then
    printf 'Usage: %s [logloom binary]\n' "${BASH_SOURCE[0]}" >&2
    exit 2
fi

if (($# == 1)); then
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
        printf 'No Logloom binary found. Set LOGLOOM_BIN or build target/debug/logloom / target/release/logloom.\n' >&2
        exit 1
    fi
fi

if [[ $logloom_bin != /* ]]; then
    logloom_bin="$PWD/$logloom_bin"
fi
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom binary is not executable: %s\n' "$logloom_bin" >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf 'python3 is required for the field statistics smoke test.\n' >&2
    exit 1
fi

python3 - "$logloom_bin" <<'PY'
import csv
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.parse import urlencode
from urllib.request import urlopen


binary = Path(sys.argv[1]).resolve()
from_time = "2026-12-16T10:00:00Z"
to_time = "2026-12-16T10:00:10Z"
field_name = "context.service"


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fetch(base_url, endpoint, parameters):
    url = f"{base_url}{endpoint}?{urlencode(parameters)}"
    try:
        with urlopen(url, timeout=10) as response:
            return response.headers, response.read()
    except HTTPError as error:
        body = error.read().decode("utf-8", errors="replace")
        raise AssertionError(f"{endpoint} returned HTTP {error.code}: {body}") from error
    except URLError as error:
        raise AssertionError(f"Could not request {endpoint}: {error}") from error


def run_cli(arguments):
    result = subprocess.run(
        [str(binary), "field-stats", *map(str, arguments)],
        cwd=directory,
        env=environment,
        capture_output=True,
        text=True,
        check=False,
    )
    require(
        result.returncode == 0,
        f"CLI command failed ({result.returncode}): {result.stderr}",
    )
    return result


def stop_server(process):
    if process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def json_record(timestamp, service, message):
    return json.dumps(
        {
            "timestamp": timestamp,
            "level": "INFO",
            "context": {"service": service},
            "message": message,
        },
        ensure_ascii=False,
        separators=(",", ":"),
    )


with tempfile.TemporaryDirectory(prefix="logloom-field-stats-") as temporary_directory:
    directory = Path(temporary_directory)
    api_log = directory / "api, primary.jsonl"
    worker_log = directory / "worker.log"
    server_log = directory / "server.log"
    api_lines = [
        json_record(from_time, "api", "nested JSON at lower boundary"),
        json_record("2026-12-16T10:00:05Z", "worker", "nested JSON middle record"),
        json_record(to_time, "api", "nested JSON at upper boundary"),
    ]
    worker_lines = [
        f'{from_time} INFO context.service=api message="key value lower boundary"',
        '2026-12-16T10:00:15Z INFO context.service=worker message="outside range"',
        'INFO context.service=api message="undated key value record"',
    ]
    api_log.write_text("\n".join(api_lines) + "\n", encoding="utf-8")
    worker_log.write_text("\n".join(worker_lines) + "\n", encoding="utf-8")
    source_hashes = {path: digest(path) for path in (api_log, worker_log)}

    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(directory / "bookmarks.json")
    environment["LOGLOOM_SAVED_SEARCHES"] = str(directory / "saved-searches.json")
    with server_log.open("w", encoding="utf-8") as output:
        process = subprocess.Popen(
            [str(binary), str(api_log), str(worker_log), "--no-open"],
            cwd=directory,
            env=environment,
            stdout=output,
            stderr=subprocess.STDOUT,
            text=True,
        )

    try:
        deadline = time.monotonic() + 15
        url_pattern = re.compile(r"http://127\.0\.0\.1:\d+/")
        base_url = None
        while time.monotonic() < deadline:
            if process.poll() is not None:
                break
            startup_output = server_log.read_text(encoding="utf-8", errors="replace")
            match = url_pattern.search(startup_output)
            if match:
                base_url = match.group(0).rstrip("/")
                break
            time.sleep(0.1)
        if base_url is None:
            startup_output = server_log.read_text(encoding="utf-8", errors="replace")
            raise AssertionError(f"Local workbench did not start:\n{startup_output}")

        _, stats_body = fetch(base_url, "/api/field-stats", {"field": field_name})
        stats = json.loads(stats_body.decode("utf-8"))
        require(stats["field"] == field_name, f"Unexpected field name: {stats!r}")
        require(stats["total_groups"] == 2, f"Expected 2 field groups: {stats!r}")
        require(stats["total_entries"] == 6, f"Expected 6 field entries: {stats!r}")
        groups = {group["value"]: group for group in stats["groups"]}
        require(set(groups) == {"api", "worker"}, f"Unexpected grouped values: {groups!r}")
        require(groups["api"]["count"] == 4, f"Expected api count 4: {groups['api']!r}")
        require(
            groups["worker"]["count"] == 2,
            f"Expected worker count 2: {groups['worker']!r}",
        )
        api_group_entries = groups["api"]["entries"]
        require(
            any(entry["raw"] == api_lines[0] for entry in api_group_entries),
            "Nested JSON field was not included in its value group",
        )
        require(
            any(entry["raw"] == worker_lines[0] for entry in api_group_entries),
            "key=value field was not included in its value group",
        )

        _, filtered_stats_body = fetch(
            base_url,
            "/api/field-stats",
            {
                "field": field_name,
                "source": str(api_log),
                "from": from_time,
                "to": to_time,
            },
        )
        filtered_stats = json.loads(filtered_stats_body.decode("utf-8"))
        filtered_groups = {group["value"]: group for group in filtered_stats["groups"]}
        require(
            filtered_stats["total_entries"] == 3 and filtered_stats["total_groups"] == 2,
            f"Source and inclusive time filters returned unexpected stats: {filtered_stats!r}",
        )
        require(
            filtered_groups["api"]["count"] == 2
            and filtered_groups["worker"]["count"] == 1,
            f"Filtered group counts are incorrect: {filtered_groups!r}",
        )
        filtered_locations = {
            entry["line_number"]
            for group in filtered_stats["groups"]
            for entry in group["entries"]
        }
        require(filtered_locations == {1, 2, 3}, f"Unexpected filtered lines: {filtered_locations}")

        export_filter = {
            "field": field_name,
            "value": "api",
            "source": str(worker_log),
            "from": from_time,
            "to": to_time,
        }
        _, search_body = fetch(base_url, "/api/search", export_filter)
        search = json.loads(search_body.decode("utf-8"))
        require(search["total"] == 1 and len(search["results"]) == 1, f"Unexpected search: {search!r}")
        require(
            search["results"][0]["raw"] == worker_lines[0],
            "Field-filtered search did not return the matching key=value source line",
        )

        jsonl_headers, jsonl_body = fetch(
            base_url, "/api/export", {**export_filter, "format": "jsonl"}
        )
        require(
            jsonl_headers.get_content_type() == "application/x-ndjson",
            f"Unexpected JSONL content type: {jsonl_headers.get_content_type()!r}",
        )
        jsonl_rows = [json.loads(line) for line in jsonl_body.decode("utf-8").splitlines()]
        require(len(jsonl_rows) == 1, f"Expected one exported JSONL row: {jsonl_rows!r}")
        require(
            jsonl_rows[0]["raw"] == worker_lines[0]
            and jsonl_rows[0]["line_number"] == 1
            and jsonl_rows[0]["source"] == str(worker_log),
            f"JSONL export lost source location or raw content: {jsonl_rows[0]!r}",
        )
        require(
            jsonl_rows[0]["fields"][field_name] == "api",
            f"JSONL export lost the parsed field: {jsonl_rows[0]!r}",
        )

        csv_headers, csv_body = fetch(
            base_url, "/api/export", {**export_filter, "format": "csv"}
        )
        require(
            csv_headers.get_content_type() == "text/csv",
            f"Unexpected CSV content type: {csv_headers.get_content_type()!r}",
        )
        csv_reader = csv.DictReader(io.StringIO(csv_body.decode("utf-8")))
        expected_header = [
            "id",
            "source",
            "line_number",
            "timestamp",
            "level",
            "message",
            "raw",
            "fields",
        ]
        require(
            csv_reader.fieldnames == expected_header,
            f"Unexpected CSV header: {csv_reader.fieldnames!r}",
        )
        csv_rows = list(csv_reader)
        require(len(csv_rows) == 1, f"Expected one exported CSV row: {csv_rows!r}")
        require(
            csv_rows[0]["raw"] == worker_lines[0]
            and csv_rows[0]["source"] == str(worker_log)
            and int(csv_rows[0]["line_number"]) == 1
            and json.loads(csv_rows[0]["fields"])[field_name] == "api",
            f"CSV export lost source, location, raw content, or parsed fields: {csv_rows[0]!r}",
        )

        cli_json_path = directory / "cli-stats.json"
        run_cli(
            [
                api_log,
                worker_log,
                "--field",
                field_name,
                "--format",
                "json",
                "--output",
                cli_json_path,
            ]
        )
        cli_stats = json.loads(cli_json_path.read_text(encoding="utf-8"))
        cli_groups = {group["value"]: group for group in cli_stats["groups"]}
        require(
            cli_stats["field"] == field_name
            and cli_stats["recognized"] is True
            and cli_stats["total_entries"] == 6
            and cli_stats["total_groups"] == 2,
            f"CLI returned unexpected unfiltered statistics: {cli_stats!r}",
        )
        require(
            {value: group["count"] for value, group in cli_groups.items()}
            == {"api": 4, "worker": 2},
            f"CLI returned unexpected grouped counts: {cli_groups!r}",
        )

        cli_value_path = directory / "cli-value-filtered-stats.json"
        run_cli(
            [
                api_log,
                worker_log,
                "--field",
                field_name,
                "--value",
                "WORK",
                "--format",
                "json",
                "--output",
                cli_value_path,
            ]
        )
        cli_value_stats = json.loads(cli_value_path.read_text(encoding="utf-8"))
        require(
            cli_value_stats["recognized"] is True
            and cli_value_stats["total_entries"] == 2
            and {group["value"]: group["count"] for group in cli_value_stats["groups"]}
            == {"worker": 2},
            f"CLI value filter returned unexpected statistics: {cli_value_stats!r}",
        )

        cli_no_match_path = directory / "cli-no-match-stats.json"
        run_cli(
            [
                api_log,
                worker_log,
                "--field",
                field_name,
                "--value",
                "missing",
                "--format",
                "json",
                "--output",
                cli_no_match_path,
            ]
        )
        cli_no_match_stats = json.loads(cli_no_match_path.read_text(encoding="utf-8"))
        require(
            cli_no_match_stats["recognized"] is True
            and cli_no_match_stats["total_entries"] == 0
            and cli_no_match_stats["groups"] == [],
            f"CLI lost field recognition when value filtering found no matches: {cli_no_match_stats!r}",
        )

        cli_filter_arguments = [
            api_log,
            worker_log,
            "--field",
            field_name,
            "--source",
            api_log,
            "--from",
            from_time,
            "--to",
            to_time,
        ]
        cli_filtered_json_path = directory / "cli-filtered-stats.json"
        run_cli(
            [
                *cli_filter_arguments,
                "--format",
                "json",
                "--output",
                cli_filtered_json_path,
            ]
        )
        cli_filtered_stats = json.loads(
            cli_filtered_json_path.read_text(encoding="utf-8")
        )
        cli_filtered_groups = {
            group["value"]: group for group in cli_filtered_stats["groups"]
        }
        require(
            cli_filtered_stats["total_entries"] == 3
            and cli_filtered_stats["total_groups"] == 2
            and {
                value: group["count"] for value, group in cli_filtered_groups.items()
            }
            == {"api": 2, "worker": 1},
            f"CLI source/time-filtered JSON returned unexpected groups: {cli_filtered_stats!r}",
        )

        cli_csv_path = directory / "cli-filtered-stats.csv"
        run_cli(
            [
                *cli_filter_arguments,
                "--format",
                "csv",
                "--output",
                cli_csv_path,
            ]
        )
        cli_csv_reader = csv.DictReader(
            io.StringIO(cli_csv_path.read_text(encoding="utf-8"))
        )
        expected_cli_csv_header = [
            "field",
            "value",
            "count",
            "share_percent",
            "first_id",
            "first_timestamp",
            "first_source",
            "first_line_number",
            "last_id",
            "last_timestamp",
            "last_source",
            "last_line_number",
        ]
        require(
            cli_csv_reader.fieldnames == expected_cli_csv_header,
            f"Unexpected CLI CSV header: {cli_csv_reader.fieldnames!r}",
        )
        cli_csv_rows = list(cli_csv_reader)
        cli_csv_groups = {row["value"]: row for row in cli_csv_rows}
        require(
            {value: int(row["count"]) for value, row in cli_csv_groups.items()}
            == {"api": 2, "worker": 1},
            f"CLI source/time-filtered CSV returned unexpected groups: {cli_csv_rows!r}",
        )
        require(
            all(row["field"] == field_name for row in cli_csv_rows)
            and all(row["first_source"] == str(api_log) for row in cli_csv_rows)
            and cli_csv_groups["api"]["first_line_number"] == "1"
            and cli_csv_groups["api"]["last_line_number"] == "3"
            and cli_csv_groups["worker"]["first_line_number"] == "2",
            f"CLI CSV lost its filtered source or line locations: {cli_csv_rows!r}",
        )
    finally:
        stop_server(process)

    for path, original_hash in source_hashes.items():
        require(digest(path) == original_hash, f"Source log was modified: {path}")

print("Field statistics smoke test passed: API and CLI grouping, filters, exports, and source integrity.")
PY
