#!/usr/bin/env python3
"""Run a real-CLI recovery check against the committed release-failure log."""

from __future__ import annotations

import argparse
import os
import subprocess
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
FIXTURE = ROOT / "tests" / "fixtures" / "release-failure.jsonl"
EXPECTED_RECORD = (
    '{"timestamp":"2026-12-10T10:05:00Z","level":"error",'
    '"msg":"数据库连接池耗尽，等待连接超时 30 秒","service":"api"}'
)


def resolve_binary(configured: Path | None) -> Path:
    if configured is not None:
        candidates = [configured]
    elif os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN"):
        candidates = [Path(os.environ.get("LOGLOOM_BINARY") or os.environ["LOGLOOM_BIN"])]
    else:
        target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target_dir.is_absolute():
            target_dir = ROOT / target_dir
        binary_name = "logloom.exe" if os.name == "nt" else "logloom"
        candidates = [target_dir / "debug" / binary_name, target_dir / "release" / binary_name]

    for candidate in candidates:
        if not candidate.is_absolute():
            candidate = Path.cwd() / candidate
        candidate = candidate.resolve()
        if candidate.is_file() and os.access(candidate, os.X_OK):
            return candidate

    searched = ", ".join(str(candidate) for candidate in candidates)
    raise SystemExit(f"No executable Logloom binary found (searched: {searched}).")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="path to the logloom executable")
    args = parser.parse_args()
    binary = resolve_binary(args.binary)

    result = subprocess.run(
        [str(binary), "--level", "ERROR", str(FIXTURE)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if result.returncode != 0:
        raise AssertionError(
            f"Logloom recovery query failed with exit code {result.returncode}:\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )

    expected = [
        "日志筛选结果（1 条）：",
        f"{FIXTURE}:6: {EXPECTED_RECORD}",
    ]
    if result.stdout.splitlines() != expected or result.stderr:
        raise AssertionError(
            f"unexpected recovery query output:\n"
            f"expected stdout: {expected!r}\n"
            f"actual stdout: {result.stdout!r}\n"
            f"actual stderr: {result.stderr!r}"
        )

    print("Logloom CI recovery smoke test passed.")


if __name__ == "__main__":
    main()
