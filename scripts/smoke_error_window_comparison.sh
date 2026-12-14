#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
binary="${1:-$repo_root/target/release/logloom}"
output_dir="${LOGLOOM_SMOKE_OUTPUT_DIR:-$repo_root/.browser-smoke/error-window-comparison}"

if [[ "$binary" == "target/release/logloom" ]]; then
  binary="$repo_root/$binary"
fi
if [[ ! -x "$binary" && "$binary" == "$repo_root/target/release/logloom" ]]; then
  cargo_target_dir="$(cargo metadata --no-deps --format-version 1 | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')"
  alternate_binary="$cargo_target_dir/release/logloom"
  if [[ -x "$alternate_binary" ]]; then
    binary="$alternate_binary"
  fi
fi

mkdir -p "$output_dir"
if python3 "$repo_root/scripts/smoke_error_window_comparison.py" \
  --binary "$binary" \
  --output-dir "$output_dir"; then
  smoke_exit=0
else
  smoke_exit=$?
fi

printf 'shell_script=%s\n' "$smoke_exit" >> "$output_dir/exit-codes.txt"
printf '冒烟验证退出码：%s\n产物目录：%s\n' "$smoke_exit" "$output_dir"
exit "$smoke_exit"
