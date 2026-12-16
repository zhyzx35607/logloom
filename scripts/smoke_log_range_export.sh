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
        printf '未找到 Logloom 可执行文件。请设置 LOGLOOM_BIN，或先构建 target/debug/logloom / target/release/logloom。\n' >&2
        exit 1
    fi
fi

if [[ ! -x $logloom_bin ]]; then
    printf 'LOGLOOM_BIN 不可执行：%s\n' "$logloom_bin" >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    printf '验证 JSONL 导出需要 python3。\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-range-export.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

input="$tmp_dir/service range.log"
output="$tmp_dir/range.jsonl"
empty_output="$tmp_dir/empty-range.jsonl"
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

python3 - "$input" "$output" "$empty_output" "$export_output" "$empty_output_message" <<'PY'
import json
import pathlib
import sys

input_path, output_path, empty_path = map(pathlib.Path, sys.argv[1:4])
export_output, empty_output_message = sys.argv[4:6]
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
PY

printf '日志时间范围与导出冒烟验证通过。\n'
