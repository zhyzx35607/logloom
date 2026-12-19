#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (( $# > 1 )); then
    printf '用法：%s [logloom 二进制文件]\n' "${BASH_SOURCE[0]}" >&2
    exit 2
fi

if (( $# == 1 )); then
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
        printf '未找到 Logloom 可执行文件。请设置 LOGLOOM_BIN，或先构建 target/debug/logloom / target/release/logloom。\n' >&2
        exit 1
    fi
fi

if [[ $logloom_bin != /* ]]; then
    logloom_bin="$PWD/$logloom_bin"
fi
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom 二进制文件不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf '验证 JSONL 和 CSV 导出需要 python3。\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-range-export.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

input="$tmp_dir/service range.log"
output="$tmp_dir/range.jsonl"
empty_output="$tmp_dir/empty-range.jsonl"
csv_output="$tmp_dir/range.csv"
empty_csv_output="$tmp_dir/empty-range.csv"
from=2026-12-16T10:00:00Z
to=2026-12-16T10:10:00Z

cat >"$input" <<'LOG'
{"timestamp":"2026-12-16T09:59:59Z","level":"INFO","message":"before range"}
{"timestamp":"2026-12-16T10:00:00Z","level":"INFO","message":"at from boundary"}
{"timestamp":"2026-12-16T10:05:00Z","level":"WARN","message":"inside range"}
{"timestamp":"2026-12-16T10:10:00Z","level":"ERROR","message":"at to boundary"}
{"timestamp":"2026-12-16T10:10:01Z","level":"INFO","message":"after range"}
LOG

export_output=$("$logloom_bin" export "$input" --format jsonl --output "$output" --from "$from" --to "$to")
empty_output_message=$("$logloom_bin" export "$input" --format jsonl --output "$empty_output" \
    --from "$from" --to "$to" --query no-such-range-record)
"$logloom_bin" export "$input" --format csv --output "$csv_output" --from "$from" --to "$to"
"$logloom_bin" export "$input" --format csv --output "$empty_csv_output" \
    --from "$from" --to "$to" --query no-such-range-record

python3 - "$input" "$output" "$empty_output" "$csv_output" "$empty_csv_output" \
    "$export_output" "$empty_output_message" "$logloom_bin" <<'PY'
import csv
import json
import pathlib
import subprocess
import sys

input_path, output_path, empty_path, csv_path, empty_csv_path = map(pathlib.Path, sys.argv[1:6])
export_output, empty_output_message, logloom_bin = sys.argv[6:9]
source_lines = input_path.read_text(encoding="utf-8").splitlines()
rows = [json.loads(line) for line in output_path.read_text(encoding="utf-8").splitlines()]

assert len(rows) == 3, f"expected three inclusive-range records, got {len(rows)}"
assert [row["timestamp"] for row in rows] == [
    "2026-12-16T10:00:00Z",
    "2026-12-16T10:05:00Z",
    "2026-12-16T10:10:00Z",
], "from/to boundaries must be included and out-of-range records excluded"
assert [row["line_number"] for row in rows] == [2, 3, 4], "exported source line numbers are incorrect"
assert all(row["source"] == str(input_path) for row in rows), "exported source path is incorrect"
assert [row["message"] for row in rows] == [
    "at from boundary",
    "inside range",
    "at to boundary",
], "exported messages are incorrect"
assert [row["raw"] for row in rows] == source_lines[1:4], "export did not preserve raw log content"
assert "命中 3 条" in export_output, f"CLI did not report three matches: {export_output!r}"
assert empty_path.read_bytes() == b"", "no-match JSONL export should be empty"
assert "没有匹配的日志" in empty_output_message, (
    f"CLI did not print the no-match hint: {empty_output_message!r}"
)
assert str(empty_path) in empty_output_message, "no-match hint did not name the output file"

with csv_path.open(newline="", encoding="utf-8") as stream:
    reader = csv.DictReader(stream)
    assert reader.fieldnames == [
        "id", "source", "line_number", "timestamp", "level", "message", "raw", "fields"
    ], "CSV header is incorrect"
    csv_rows = list(reader)
assert [int(row["line_number"]) for row in csv_rows] == [2, 3, 4], (
    "CSV time range must include both boundaries and preserve source order"
)
for field in ("source", "timestamp", "message", "raw"):
    assert [row[field] for row in csv_rows] == [row[field] for row in rows], (
        f"CSV {field} does not match the JSONL range export"
    )
assert empty_csv_path.read_text(encoding="utf-8") == (
    "id,source,line_number,timestamp,level,message,raw,fields\n"
), "no-match CSV export should contain only its header"

invalid_ranges = [
    ("invalid-from", ["--from", "not-a-time"], "--from 时间格式无效"),
    ("invalid-to", ["--to", "not-a-time"], "--to 时间格式无效"),
    (
        "reversed-range",
        ["--from", "2026-12-16T10:10:00Z", "--to", "2026-12-16T10:00:00Z"],
        "--from 不能晚于 --to",
    ),
]
for name, bounds, expected_error in invalid_ranges:
    invalid_output = output_path.parent / f"{name}.jsonl"
    result = subprocess.run(
        [logloom_bin, "export", str(input_path), "--format", "jsonl",
         "--output", str(invalid_output), *bounds],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode != 0, f"{name} should fail"
    assert expected_error in result.stderr + result.stdout, (
        f"{name} did not report the expected validation error: {result.stderr!r}"
    )
    assert not invalid_output.exists(), f"{name} created an output file"
PY

printf '日志时间范围与导出冒烟验证通过。\n'
