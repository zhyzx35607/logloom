#!/usr/bin/env python3
"""Exercise the terminal ``logloom follow`` command end to end.

The check starts with a pre-populated log, appends a filtered record in two
steps, and stops the real process with SIGINT.  It deliberately uses a
temporary file so the command's no-replay and no-mutation guarantees are
observable without relying on a shell-specific timeout or pipeline.
"""

from __future__ import annotations

import argparse
import os
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
QUERY = "live-follow-smoke-token"
TIMEOUT = 10.0


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "binary",
        nargs="?",
        type=Path,
        help="path to the logloom binary (defaults to LOGLOOM_BINARY or target/*/logloom)",
    )
    parser.add_argument(
        "--binary",
        dest="binary_option",
        type=Path,
        help="path to the logloom binary (alternative to the positional argument)",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=TIMEOUT,
        help="seconds to wait for each live-follow transition (default: %(default)s)",
    )
    return parser.parse_args()


def resolve_binary(args: argparse.Namespace) -> Path:
    if args.binary is not None and args.binary_option is not None:
        raise SystemExit("specify the binary either positionally or with --binary, not both")

    configured = args.binary_option or args.binary
    if configured is not None:
        candidates = [configured]
    else:
        configured_env = os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN")
        if configured_env:
            candidates = [Path(configured_env)]
        else:
            target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
            if not target_dir.is_absolute():
                target_dir = ROOT / target_dir
            binary_name = "logloom.exe" if os.name == "nt" else "logloom"
            candidates = [
                target_dir / "debug" / binary_name,
                target_dir / "release" / binary_name,
            ]

    resolved = []
    for candidate in candidates:
        if not candidate.is_absolute():
            candidate = Path.cwd() / candidate
        candidate = candidate.resolve()
        resolved.append(candidate)
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate

    searched = ", ".join(str(candidate) for candidate in resolved)
    raise SystemExit(f"logloom binary not found or not executable: {searched}")


def stop_process(process: subprocess.Popen[str]) -> None:
    if process is None or process.poll() is not None:
        return
    process.send_signal(signal.SIGINT)
    try:
        process.wait(timeout=3)
        return
    except subprocess.TimeoutExpired:
        process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def append(path: Path, text: str) -> None:
    with path.open("a", encoding="utf-8") as output:
        output.write(text)


def check_follow(binary: Path, timeout: float) -> None:
    initial_match = f"ERROR {QUERY} preexisting match"
    startup_partial = f"ERROR {QUERY} partial line present at startup"
    completed_partial = f"{startup_partial} completed after startup"
    appended_match = f"ERROR {QUERY} appended match"
    keyword_nonmatch = f"ERROR unrelated-token appended non-match"
    level_nonmatch = f"WARN {QUERY} appended non-match"
    initial = f"INFO startup\n{initial_match}\n{startup_partial}"
    appended = f" completed after startup\n{appended_match}\n{keyword_nonmatch}\n{level_nonmatch}\n"

    with tempfile.TemporaryDirectory(prefix="logloom-live-follow-smoke-") as temporary_dir:
        directory = Path(temporary_dir)
        log_path = (directory / "application.log").resolve()
        output_path = directory / "follow.out"
        log_path.write_text(initial, encoding="utf-8")
        expected_contents = initial + appended

        def output() -> str:
            return output_path.read_text(encoding="utf-8", errors="replace") if output_path.exists() else ""

        def wait_for_output(expected: str) -> None:
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                captured = output()
                if expected in captured:
                    return
                if process.poll() is not None:
                    break
                time.sleep(0.05)
            raise AssertionError(
                f"timed out waiting for {expected!r}; exit code {process.poll()}\n{output()}"
            )

        def assert_quiet(duration: float, forbidden: tuple[str, ...]) -> None:
            deadline = time.monotonic() + duration
            while time.monotonic() < deadline:
                captured = output()
                for value in forbidden:
                    if value in captured:
                        raise AssertionError(f"unexpected output {value!r}:\n{captured}")
                if process.poll() is not None:
                    raise AssertionError(
                        f"follow exited unexpectedly with status {process.returncode}:\n{captured}"
                    )
                time.sleep(0.05)

        process = None
        try:
            with output_path.open("w", encoding="utf-8") as output_file:
                process = subprocess.Popen(
                    [
                        str(binary),
                        "follow",
                        "--file",
                        str(log_path),
                        "--query",
                        QUERY,
                        "--level",
                        "ERROR",
                    ],
                    cwd=ROOT,
                    stdout=output_file,
                    stderr=subprocess.STDOUT,
                    text=True,
                )
                wait_for_output("实时跟随已启动")
                if initial_match in output():
                    raise AssertionError("an existing matching line was replayed")

                append(log_path, " completed after startup\n")
                partial_line = f"{log_path}:3: {completed_partial}"
                wait_for_output(partial_line)

                # A pending line must remain silent until its newline arrives.
                append(log_path, appended_match)
                assert_quiet(0.4, (appended_match,))
                append(log_path, "\n")
                expected_line = f"{log_path}:4: {appended_match}"
                wait_for_output(expected_line)

                append(log_path, f"{keyword_nonmatch}\n{level_nonmatch}\n")
                assert_quiet(0.4, (keyword_nonmatch, level_nonmatch))

                stop_process(process)
                captured = output()
            if process.returncode != 0:
                raise AssertionError(
                    f"follow exited with status {process.returncode} after SIGINT:\n{captured}"
                )
            if "实时跟随已停止。日志文件未被修改。" not in captured:
                raise AssertionError(f"follow did not report a graceful stop:\n{captured}")
            source_lines = [line for line in captured.splitlines() if line.startswith(f"{log_path}:")]
            if source_lines != [partial_line, expected_line]:
                raise AssertionError(f"unexpected emitted source lines: {source_lines!r}\n{captured}")
            if log_path.read_text(encoding="utf-8") != expected_contents:
                raise AssertionError("the CLI modified the log file")
        finally:
            if process is not None:
                stop_process(process)


def main() -> int:
    args = parse_args()
    if args.timeout <= 0:
        raise SystemExit("--timeout must be greater than zero")
    binary = resolve_binary(args)
    check_follow(binary, args.timeout)
    print("live log follow smoke check passed")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except AssertionError as error:
        print(f"live log follow smoke check failed: {error}", file=sys.stderr)
        raise SystemExit(1)
