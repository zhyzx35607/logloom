#!/usr/bin/env bash
set -euo pipefail

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd -- "$script_dir/.." && pwd)

if (($# > 1)); then
    printf 'Usage: %s [LOGLOOM_BINARY]\n' "${BASH_SOURCE[0]}" >&2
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
        printf 'No Logloom binary found. Pass its path or set LOGLOOM_BIN.\n' >&2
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

tmp_parent=${TMPDIR:-/tmp}
tmp_dir=$(mktemp -d "${tmp_parent%/}/logloom-live-follow.XXXXXX")
tmp_dir=$(cd -- "$tmp_dir" && pwd)
log_file="$tmp_dir/application.log"
expected_file="$tmp_dir/expected.log"
output_file="$tmp_dir/follow.out"
follow_pid=

process_is_running() {
    local state
    state=$(ps -o stat= -p "$1" 2>/dev/null || true)
    state=${state//[[:space:]]/}
    [[ -n $state && $state != Z* ]]
}

cleanup() {
    local exit_status=$?
    trap - EXIT INT TERM
    if [[ -n ${follow_pid:-} ]]; then
        kill -INT "$follow_pid" 2>/dev/null || true
        for ((attempt = 0; attempt < 30; attempt++)); do
            process_is_running "$follow_pid" || break
            sleep 0.1
        done
        if process_is_running "$follow_pid"; then
            kill -TERM "$follow_pid" 2>/dev/null || true
            for ((attempt = 0; attempt < 10; attempt++)); do
                process_is_running "$follow_pid" || break
                sleep 0.1
            done
        fi
        if process_is_running "$follow_pid"; then
            kill -KILL "$follow_pid" 2>/dev/null || true
        fi
        wait "$follow_pid" 2>/dev/null || true
    fi
    rm -rf -- "$tmp_dir"
    exit "$exit_status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fail() {
    printf 'Live log follow smoke test failed: %s\n' "$1" >&2
    if [[ -f $output_file ]]; then
        cat "$output_file" >&2
    fi
    exit 1
}

wait_for_output() {
    local expected=$1
    local deadline=$((SECONDS + 10))
    while ((SECONDS < deadline)); do
        grep -Fq -- "$expected" "$output_file" && return 0
        if ! process_is_running "$follow_pid"; then
            fail "follow exited before producing expected output: $expected"
        fi
        sleep 0.1
    done
    fail "timed out waiting for output: $expected"
}

query='live-follow-smoke-token'
initial_match="ERROR $query preexisting match"
appended_match="ERROR $query appended match"
keyword_nonmatch='ERROR unrelated-token appended non-match'
level_nonmatch="WARN $query appended non-match"
printf 'INFO startup\n%s' "$initial_match" >"$log_file"
cp -- "$log_file" "$expected_file"

"$logloom_bin" follow "$log_file" --query "$query" --level ERROR >"$output_file" 2>&1 &
follow_pid=$!
wait_for_output '实时跟随已启动'
sleep 0.4
if grep -Fq -- "$log_file:2: $initial_match" "$output_file"; then
    fail 'an existing matching line was replayed'
fi

printf '\n%s\n' "$appended_match" >>"$log_file"
printf '\n%s\n' "$appended_match" >>"$expected_file"
expected_output="$log_file:3: $appended_match"
wait_for_output "$expected_output"

printf '%s\n%s\n' "$keyword_nonmatch" "$level_nonmatch" >>"$log_file"
printf '%s\n%s\n' "$keyword_nonmatch" "$level_nonmatch" >>"$expected_file"
sleep 0.4
if grep -Fq -- 'appended non-match' "$output_file"; then
    fail 'an appended line that failed a keyword or level filter was printed'
fi
source_output_count=$(grep -Fc -- "$log_file:" "$output_file" || true)
if [[ $source_output_count != 1 ]]; then
    fail "expected exactly one emitted source line, got $source_output_count"
fi

kill -INT "$follow_pid"
for ((attempt = 0; attempt < 50; attempt++)); do
    process_is_running "$follow_pid" || break
    sleep 0.1
done
if process_is_running "$follow_pid"; then
    fail 'follow did not stop after Ctrl-C'
fi
if wait "$follow_pid"; then
    follow_status=0
else
    follow_status=$?
fi
follow_pid=
if ((follow_status != 0)); then
    fail "follow exited with status $follow_status after Ctrl-C"
fi
if ! grep -Fq -- '实时跟随已停止。日志文件未被修改。' "$output_file"; then
    fail 'follow did not report a graceful stop'
fi
if ! cmp -s "$expected_file" "$log_file"; then
    fail 'the CLI modified the log beyond the lines appended by this test'
fi

printf 'Captured live output:\n'
cat "$output_file"
printf 'Live log follow smoke test passed.\n'
