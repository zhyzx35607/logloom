#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if [[ -n ${LOGLOOM_BIN:-} ]]; then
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

if [[ ! -x $logloom_bin ]]; then
    printf 'LOGLOOM_BIN is not executable: %s\n' "$logloom_bin" >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf 'python3 is required for validating the exported JSONL and CSV.\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-filtered-export.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

input="$tmp_dir/service,primary.log"
jsonl_output="$tmp_dir/filtered.jsonl"
csv_output="$tmp_dir/filtered.csv"
empty_jsonl_output="$tmp_dir/empty.jsonl"
empty_csv_output="$tmp_dir/empty.csv"

cat >"$input" <<'LOG'
{"timestamp":"2026-02-03T09:02:00Z","level":"INFO","message":"include first, with \"quotes\"\nand second line","request_id":"req-1"}
{"timestamp":"2026-02-03T09:01:00Z","level":"ERROR","message":"exclude this record","request_id":"req-x"}
{"timestamp":"2026-02-03T09:00:00Z","level":"WARN","message":"include second","request_id":"req-2"}
LOG

"$logloom_bin" export "$input" --format jsonl --query include --output "$jsonl_output"
"$logloom_bin" export "$input" --format csv --query include --output "$csv_output"
"$logloom_bin" export "$input" --format jsonl --query no-such-record --output "$empty_jsonl_output"
"$logloom_bin" export "$input" --format csv --query no-such-record --output "$empty_csv_output"

python3 - "$input" "$jsonl_output" "$csv_output" "$empty_jsonl_output" "$empty_csv_output" <<'PY'
import csv
import json
import pathlib
import sys

input_path, jsonl_path, csv_path, empty_jsonl_path, empty_csv_path = map(pathlib.Path, sys.argv[1:])
source = str(input_path)
input_lines = input_path.read_text(encoding="utf-8").splitlines()

jsonl_rows = [json.loads(line) for line in jsonl_path.read_text(encoding="utf-8").splitlines()]
assert len(jsonl_rows) == 2, f"expected 2 JSONL rows, got {len(jsonl_rows)}"
assert [row["line_number"] for row in jsonl_rows] == [1, 3], "JSONL rows lost source order or filter"
assert [row["timestamp"] for row in jsonl_rows] == [
    "2026-02-03T09:02:00Z",
    "2026-02-03T09:00:00Z",
], "JSONL timestamps are incorrect or reordered"
assert all(row["source"] == source for row in jsonl_rows), "JSONL source is incorrect"
assert [row["fields"]["request_id"] for row in jsonl_rows] == ["req-1", "req-2"]
assert jsonl_rows[0]["message"] == 'include first, with "quotes"\nand second line'
assert [row["raw"] for row in jsonl_rows] == [input_lines[0], input_lines[2]]

with csv_path.open(newline="", encoding="utf-8") as stream:
    csv_reader = csv.DictReader(stream)
    assert csv_reader.fieldnames == [
        "id", "source", "line_number", "timestamp", "level", "message", "raw", "fields"
    ], "CSV header is incorrect"
    csv_rows = list(csv_reader)
assert len(csv_rows) == 2, f"expected 2 CSV rows, got {len(csv_rows)}"
assert [int(row["line_number"]) for row in csv_rows] == [1, 3], "CSV rows lost source order or filter"
assert [row["timestamp"] for row in csv_rows] == [
    "2026-02-03T09:02:00Z",
    "2026-02-03T09:00:00Z",
], "CSV timestamps are incorrect or reordered"
assert all(row["source"] == source for row in csv_rows), "CSV source is incorrect"
assert [json.loads(row["fields"])["request_id"] for row in csv_rows] == ["req-1", "req-2"]
assert csv_rows[0]["message"] == jsonl_rows[0]["message"]
assert csv_rows[0]["raw"] == input_lines[0]

csv_text = csv_path.read_text(encoding="utf-8")
assert f'"{source}"' in csv_text, "CSV source cell did not escape its comma"
assert '""quotes""' in csv_text, "CSV message cell did not escape embedded quotes"
assert empty_jsonl_path.read_bytes() == b"", "no-match JSONL export should be empty"
assert empty_csv_path.read_text(encoding="utf-8") == (
    "id,source,line_number,timestamp,level,message,raw,fields\n"
), "no-match CSV export should contain only its header"
PY

printf 'Filtered log export smoke test passed.\n'
