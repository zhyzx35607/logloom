#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if ! command -v cargo >/dev/null 2>&1; then
    printf 'cargo is required to build Logloom for this smoke test.\n' >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf 'python3 is required to validate the error comparison report.\n' >&2
    exit 1
fi
if ! command -v cksum >/dev/null 2>&1; then
    printf 'cksum is required to verify that input logs remain unchanged.\n' >&2
    exit 1
fi

target_dir=${CARGO_TARGET_DIR:-target}
if [[ $target_dir != /* ]]; then
    target_dir="$repo_root/$target_dir"
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-error-comparison.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

(
    cd -- "$repo_root"
    cargo build --locked --bin logloom
)
logloom_bin="$target_dir/debug/logloom"
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom build did not produce an executable: %s\n' "$logloom_bin" >&2
    exit 1
fi

before_file="$tmp_dir/before.jsonl"
after_file="$tmp_dir/after.jsonl"
report_file="$tmp_dir/comparison.json"
terminal_output="$tmp_dir/terminal.txt"

cat >"$before_file" <<'LOG'
{"timestamp":"2026-12-18T09:00:00Z","level":"INFO","message":"service started"}
{"timestamp":"2026-12-18T09:01:00Z","level":"ERROR","message":"DatabaseError: connection failed request_id=before-db-1"}
{"timestamp":"2026-12-18T09:02:00Z","level":"ERROR","message":"DatabaseError: connection failed request_id=before-db-2"}
{"timestamp":"2026-12-18T09:03:00Z","level":"ERROR","message":"TimeoutError: upstream timeout request_id=before-timeout-1"}
{"timestamp":"2026-12-18T09:04:00Z","level":"ERROR","message":"TimeoutError: upstream timeout request_id=before-timeout-2"}
{"timestamp":"2026-12-18T09:05:00Z","level":"ERROR","message":"TimeoutError: upstream timeout request_id=before-timeout-3"}
{"timestamp":"2026-12-18T09:06:00Z","level":"ERROR","message":"LegacyError: old endpoint unavailable"}
{"timestamp":"2026-12-18T09:07:00Z","level":"ERROR","message":"ValueError: stable failure request_id=before-stable"}
{"timestamp":"2026-12-18T09:09:00Z","level":"INFO","message":"service ready"}
{"timestamp":"2026-12-18T09:10:00Z","level":"NOTICE","message":"probe status unknown to parser"}
{"timestamp":"2026-12-18T09:08:00Z","level":"ERROR","message":"ValueError: Python handler failed request_id=before-python-1"}
Traceback (most recent call last):
  File "/srv/app/worker.py", line 42, in handle
    process(payload)
ValueError: invalid payload
{"timestamp":"2026-12-18T09:08:01Z","level":"ERROR","message":"IllegalStateException: Java handler failed request_id=before-java-1"}
java.lang.IllegalStateException: cache unavailable
	at com.example.Cache.get(Cache.java:42)
	at com.example.Service.handle(Service.java:88)
LOG

cat >"$after_file" <<'LOG'
{"timestamp":"2026-12-18T10:00:00Z","level":"INFO","message":"service started"}
{"timestamp":"2026-12-18T10:01:00Z","level":"ERROR","message":"DatabaseError: connection failed request_id=after-db-1"}
{"timestamp":"2026-12-18T10:02:00Z","level":"ERROR","message":"DatabaseError: connection failed request_id=after-db-2"}
{"timestamp":"2026-12-18T10:03:00Z","level":"ERROR","message":"DatabaseError: connection failed request_id=after-db-3"}
{"timestamp":"2026-12-18T10:04:00Z","level":"ERROR","message":"DatabaseError: connection failed request_id=after-db-4"}
{"timestamp":"2026-12-18T10:05:00Z","level":"ERROR","message":"TimeoutError: upstream timeout request_id=after-timeout-1"}
{"timestamp":"2026-12-18T10:06:00Z","level":"ERROR","message":"TimeoutError: upstream timeout request_id=after-timeout-2"}
{"timestamp":"2026-12-18T10:07:00Z","level":"ERROR","message":"ConfigError: new endpoint unavailable"}
{"timestamp":"2026-12-18T10:08:00Z","level":"ERROR","message":"ValueError: stable failure request_id=after-stable"}
{"timestamp":"2026-12-18T10:09:00Z","level":"INFO","message":"service ready"}
{"timestamp":"2026-12-18T10:10:00Z","level":"NOTICE","message":"probe status unknown to parser"}
{"timestamp":"2026-12-18T10:08:00Z","level":"ERROR","message":"ValueError: Python handler failed request_id=after-python-1"}
Traceback (most recent call last):
  File "/srv/app/worker.py", line 42, in handle
    process(payload)
ValueError: invalid payload
{"timestamp":"2026-12-18T10:08:01Z","level":"ERROR","message":"IllegalStateException: Java handler failed request_id=after-java-1"}
java.lang.IllegalStateException: cache unavailable
	at com.example.Cache.get(Cache.java:42)
	at com.example.Service.handle(Service.java:88)
LOG

checksums_before=$(cksum "$before_file" "$after_file")
"$logloom_bin" error-log-compare "$before_file" "$after_file" \
    --output "$report_file" >"$terminal_output"
checksums_after=$(cksum "$before_file" "$after_file")
if [[ $checksums_before != "$checksums_after" ]]; then
    printf 'Error comparison changed one or more input log files.\n' >&2
    exit 1
fi

python3 - "$report_file" "$terminal_output" <<'PY'
import json
import re
import sys
from pathlib import Path


report_path = Path(sys.argv[1])
terminal_path = Path(sys.argv[2])
report = json.loads(report_path.read_text(encoding="utf-8"))
terminal = terminal_path.read_text(encoding="utf-8")

expected_counts = {
    "added": 1,
    "removed": 1,
    "increased": 1,
    "decreased": 1,
    "unchanged": 3,
}
counts = report.get("counts")
assert counts == expected_counts, f"incorrect exported change counts: {counts!r}"

expected_sides = {
    "before": {
        "record_count": 19,
        "error_record_count": 9,
        "unrecognized_records": 8,
        "timestamp_range": {
            "earliest": "2026-12-18T09:00:00Z",
            "latest": "2026-12-18T09:10:00Z",
        },
    },
    "after": {
        "record_count": 20,
        "error_record_count": 10,
        "unrecognized_records": 8,
        "timestamp_range": {
            "earliest": "2026-12-18T10:00:00Z",
            "latest": "2026-12-18T10:10:00Z",
        },
    },
}
for side_name, expected in expected_sides.items():
    side = report.get(side_name)
    assert isinstance(side, dict), f"missing {side_name} side: {side!r}"
    for field, value in expected.items():
        assert side.get(field) == value, (
            f"incorrect {side_name}.{field}: {side.get(field)!r}; expected {value!r}"
        )

rows = report.get("rows")
assert isinstance(rows, list) and len(rows) == 7, f"incorrect comparison rows: {rows!r}"
derived_counts = {kind: 0 for kind in expected_counts}
for row in rows:
    kind = row.get("kind")
    assert kind in derived_counts, f"unknown comparison kind: {kind!r}"
    derived_counts[kind] += 1
assert derived_counts == counts, f"row classifications do not match exported counts: {derived_counts!r}"


def find_row(normalized_key):
    matches = [row for row in rows if row.get("normalized_key") == normalized_key]
    assert len(matches) == 1, f"expected one row for {normalized_key!r}; found {matches!r}"
    return matches[0]


expected_rows = {
    "databaseerror: connection failed request_id=<request_id>": ("increased", 2, 4, 2),
    "timeouterror: upstream timeout request_id=<request_id>": ("decreased", 3, 2, -1),
    "legacyerror: old endpoint unavailable": ("removed", 1, 0, -1),
    "valueerror: stable failure request_id=<request_id>": ("unchanged", 1, 1, 0),
    "configerror: new endpoint unavailable": ("added", 0, 1, 1),
    "valueerror: python handler failed request_id=<request_id>": ("unchanged", 1, 1, 0),
    "illegalstateexception: java handler failed request_id=<request_id>": ("unchanged", 1, 1, 0),
}


def locations(group, description):
    assert isinstance(group, dict), f"missing {description} error group: {group!r}"
    entries = group.get("entries")
    assert isinstance(entries, list), f"missing {description} source entries: {group!r}"
    assert group.get("count") == len(entries), f"incorrect {description} group count: {group!r}"
    for entry in entries:
        assert isinstance(entry.get("source"), str), f"missing {description} entry source: {entry!r}"
        assert isinstance(entry.get("line_number"), int), (
            f"missing {description} entry line number: {entry!r}"
        )
        assert isinstance(entry.get("raw"), str), f"missing {description} raw line: {entry!r}"
    return {(Path(entry["source"]).name, entry["line_number"]) for entry in entries}, entries


expected_locations = {
    "databaseerror: connection failed request_id=<request_id>": {
        "before": {("before.jsonl", 2), ("before.jsonl", 3)},
        "after": {("after.jsonl", 2), ("after.jsonl", 3), ("after.jsonl", 4), ("after.jsonl", 5)},
    },
    "timeouterror: upstream timeout request_id=<request_id>": {
        "before": {("before.jsonl", 4), ("before.jsonl", 5), ("before.jsonl", 6)},
        "after": {("after.jsonl", 6), ("after.jsonl", 7)},
    },
    "legacyerror: old endpoint unavailable": {
        "before": {("before.jsonl", 7)},
        "after": set(),
    },
    "valueerror: stable failure request_id=<request_id>": {
        "before": {("before.jsonl", 8)},
        "after": {("after.jsonl", 9)},
    },
    "configerror: new endpoint unavailable": {
        "before": set(),
        "after": {("after.jsonl", 8)},
    },
    "valueerror: python handler failed request_id=<request_id>": {
        "before": {("before.jsonl", 11)},
        "after": {("after.jsonl", 12)},
    },
    "illegalstateexception: java handler failed request_id=<request_id>": {
        "before": {("before.jsonl", 16)},
        "after": {("after.jsonl", 17)},
    },
}

for normalized_key, expected in expected_rows.items():
    row = find_row(normalized_key)
    actual = (row.get("kind"), row.get("before_count"), row.get("after_count"), row.get("delta"))
    assert actual == expected, f"incorrect values for {normalized_key!r}: {actual!r}"
    for side_name in ("before", "after"):
        group = row.get(side_name)
        expected_side_locations = expected_locations[normalized_key][side_name]
        if not expected_side_locations:
            assert group is None, f"unexpected {side_name} group for {normalized_key!r}: {group!r}"
            continue
        actual_locations, entries = locations(group, f"{side_name} {normalized_key}")
        assert actual_locations == expected_side_locations, (
            f"incorrect {side_name} source lines for {normalized_key!r}: {actual_locations!r}"
        )
        if "<request_id>" in normalized_key:
            request_ids = {
                match.group(1)
                for entry in entries
                if (match := re.search(r"request_id=([^\" ]+)", entry["raw"]))
            }
            assert len(request_ids) == len(entries), (
                f"normalization fixture lost distinct request IDs for {normalized_key!r}"
            )

summary = re.search(
    r"错误组变化：新增 (\d+)，消失 (\d+)，次数增加 (\d+)，次数减少 (\d+)，未变化 (\d+)",
    terminal,
)
assert summary, f"terminal output is missing the comparison summary: {terminal!r}"
summary_counts = dict(
    zip(
        ("added", "removed", "increased", "decreased", "unchanged"),
        map(int, summary.groups()),
        strict=True,
    )
)
assert summary_counts == counts, (
    f"terminal summary does not match exported JSON counts: {summary_counts!r} != {counts!r}"
)
print("Error comparison smoke test passed.")
PY
