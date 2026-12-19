#!/usr/bin/env python3
"""Smoke-test CLI and browser match-context behavior without building Logloom."""

from __future__ import annotations

import argparse
import json
import os
import queue
import re
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from urllib.parse import urlsplit, urlunsplit


ROOT = Path(__file__).resolve().parents[1]
SERVICE_LINES = [
    "2026-12-16T10:00:01Z INFO HEAD_MATCH",
    "2026-12-16T10:00:02Z INFO SERVICE_CONTEXT_BEFORE",
    "2026-12-16T10:00:03Z INFO BROWSER_TARGET OVERLAP_HIT alpha",
    "2026-12-16T10:00:04Z INFO BROWSER_TARGET OVERLAP_HIT beta",
    "2026-12-16T10:00:05Z INFO SERVICE_CONTEXT_AFTER",
    "2026-12-16T10:00:06Z INFO SERVICE_TAIL_CONTEXT",
    "2026-12-16T10:00:07Z ERROR BOUNDARY_HIT",
]
WORKER_LINES = [
    "2026-12-16T10:00:08Z INFO WORKER_SOURCE_BOUNDARY_SENTINEL",
    "2026-12-16T10:00:09Z INFO WORKER_CONTEXT_BEFORE",
    "2026-12-16T10:00:10Z ERROR BOUNDARY_HIT",
    "2026-12-16T10:00:11Z INFO WORKER_TAIL_MATCH",
]


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="release logloom binary")
    parser.add_argument("--binary", dest="binary_option", type=Path, help="release logloom binary")
    parser.add_argument("--artifact-dir", type=Path, help="evidence directory (kept after the run)")
    parser.add_argument("--timeout", type=float, default=25.0, help="server and browser timeout in seconds")
    return parser.parse_args()


def create_artifact_dir(configured: Path | None) -> Path:
    if configured is None:
        return Path(
            tempfile.mkdtemp(
                prefix="logloom-match-context-",
                dir=os.environ.get("TMPDIR") or None,
            )
        )
    artifact_dir = configured if configured.is_absolute() else ROOT / configured
    artifact_dir.mkdir(parents=True, exist_ok=True)
    return artifact_dir.resolve()


def resolve_binary(args: argparse.Namespace) -> Path:
    if args.binary is not None and args.binary_option is not None:
        raise ValueError("specify the binary either positionally or with --binary, not both")

    configured = args.binary_option or args.binary
    if configured is not None:
        candidate = configured
    elif os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN"):
        candidate = Path(os.environ.get("LOGLOOM_BINARY") or os.environ["LOGLOOM_BIN"])
    else:
        target_dir = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
        if not target_dir.is_absolute():
            target_dir = ROOT / target_dir
        name = "logloom.exe" if os.name == "nt" else "logloom"
        candidate = target_dir / "release" / name

    if not candidate.is_absolute():
        candidate = Path.cwd() / candidate
    candidate = candidate.resolve()
    if not candidate.is_file() or not os.access(candidate, os.X_OK):
        raise FileNotFoundError(
            f"release Logloom binary is missing or not executable: {candidate}; "
            "pass --binary or set LOGLOOM_BINARY (this smoke script does not build binaries)"
        )
    return candidate


def save_json(path: Path, value: object) -> None:
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def write_fixtures(input_dir: Path) -> tuple[Path, Path]:
    service_log = input_dir / "service.log"
    worker_log = input_dir / "worker.log"
    service_log.write_text("\n".join(SERVICE_LINES) + "\n", encoding="utf-8")
    worker_log.write_text("\n".join(WORKER_LINES) + "\n", encoding="utf-8")
    return service_log, worker_log


def run_cli(binary: Path, input_dir: Path, artifact_dir: Path, label: str, *arguments: str) -> str:
    command = [str(binary), *arguments]
    result = subprocess.run(
        command,
        cwd=input_dir,
        capture_output=True,
        text=True,
        check=False,
    )
    save_json(
        artifact_dir / f"cli-{label}.json",
        {
            "argv": command,
            "cwd": str(input_dir),
            "exit_code": result.returncode,
            "stdout": result.stdout,
            "stderr": result.stderr,
        },
    )
    if result.returncode != 0:
        raise AssertionError(
            f"CLI check {label} exited {result.returncode}; see cli-{label}.json"
        )
    return result.stdout


def assert_rows(
    output: str,
    expected: list[tuple[str, list[str], int, bool]],
    label: str,
) -> None:
    source_names = {source for source, _, _, _ in expected}
    actual = [
        line
        for line in output.splitlines()
        if any(line.startswith(f"{source}:") for source in source_names)
    ]
    wanted = [
        f"{source}:{line_number}: {'>' if is_match else ' '} {rows[line_number - 1]}"
        for source, rows, line_number, is_match in expected
    ]
    if actual != wanted:
        raise AssertionError(
            f"{label}: expected context rows {wanted!r}, got {actual!r}; "
            f"full output is in the matching cli-{label}.json artifact"
        )


def check_cli(binary: Path, input_dir: Path, artifact_dir: Path) -> None:
    default_output = run_cli(
        binary,
        input_dir,
        artifact_dir,
        "default-match-only",
        "--query",
        "OVERLAP_HIT",
        "service.log",
        "worker.log",
    )
    default_rows = [line for line in default_output.splitlines() if line.startswith("service.log:")]
    expected_default = [
        f"service.log:3: {SERVICE_LINES[2]}",
        f"service.log:4: {SERVICE_LINES[3]}",
    ]
    if default_rows != expected_default or "WORKER_SOURCE_BOUNDARY_SENTINEL" in default_output:
        raise AssertionError(
            "default query should print only the two matching rows; "
            "see cli-default-match-only.json"
        )

    overlap_output = run_cli(
        binary,
        input_dir,
        artifact_dir,
        "overlapping-context",
        "--query",
        "OVERLAP_HIT",
        "--before-context",
        "1",
        "--after-context",
        "1",
        "service.log",
        "worker.log",
    )
    assert_rows(
        overlap_output,
        [("service.log", SERVICE_LINES, number, number in (3, 4)) for number in range(2, 6)],
        "overlapping-context",
    )

    head_output = run_cli(
        binary,
        input_dir,
        artifact_dir,
        "head-bound",
        "--query",
        "HEAD_MATCH",
        "--before-context",
        "2",
        "--after-context",
        "2",
        "service.log",
    )
    assert_rows(
        head_output,
        [("service.log", SERVICE_LINES, number, number == 1) for number in range(1, 4)],
        "head-bound",
    )

    tail_output = run_cli(
        binary,
        input_dir,
        artifact_dir,
        "tail-bound",
        "--query",
        "WORKER_TAIL_MATCH",
        "--before-context",
        "2",
        "--after-context",
        "2",
        "worker.log",
    )
    assert_rows(
        tail_output,
        [("worker.log", WORKER_LINES, number, number == 4) for number in range(2, 5)],
        "tail-bound",
    )

    isolation_output = run_cli(
        binary,
        input_dir,
        artifact_dir,
        "source-isolation",
        "--query",
        "BOUNDARY_HIT",
        "--before-context",
        "1",
        "--after-context",
        "1",
        "--level",
        "ERROR",
        "service.log",
        "worker.log",
    )
    assert_rows(
        isolation_output,
        [
            ("service.log", SERVICE_LINES, 6, False),
            ("service.log", SERVICE_LINES, 7, True),
            ("worker.log", WORKER_LINES, 2, False),
            ("worker.log", WORKER_LINES, 3, True),
            ("worker.log", WORKER_LINES, 4, False),
        ],
        "source-isolation",
    )
    if "WORKER_SOURCE_BOUNDARY_SENTINEL" in isolation_output:
        raise AssertionError("context crossed the source boundary; see cli-source-isolation.json")


def stop_server(process: subprocess.Popen[str] | None) -> None:
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=4)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=4)


def start_server(
    binary: Path, input_dir: Path, artifact_dir: Path, timeout: float
) -> tuple[subprocess.Popen[str], threading.Thread, str]:
    command = [str(binary), "--follow", "service.log", "worker.log", "--no-open"]
    save_json(artifact_dir / "server-command.json", {"argv": command, "cwd": str(input_dir)})
    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(artifact_dir / "bookmarks.json")
    environment["LOGLOOM_SAVED_SEARCHES"] = str(artifact_dir / "saved-searches.json")
    process = subprocess.Popen(
        command,
        cwd=input_dir,
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
    )
    output_queue: queue.Queue[str] = queue.Queue()

    def collect_output() -> None:
        assert process.stdout is not None
        with (artifact_dir / "server.log").open("w", encoding="utf-8") as output:
            for line in process.stdout:
                output.write(line)
                output.flush()
                output_queue.put(line.rstrip())

    output_thread = threading.Thread(target=collect_output, daemon=True)
    output_thread.start()
    startup_lines: list[str] = []
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            line = output_queue.get(timeout=0.1)
            startup_lines.append(line)
            match = re.search(r"https?://127\.0\.0\.1:\d+(?:/[^\s]*)?", line)
            if match:
                parsed = urlsplit(match.group(0))
                base_url = urlunsplit((parsed.scheme, parsed.netloc, parsed.path, parsed.query, ""))
                save_json(artifact_dir / "server-startup.json", {"url": base_url, "lines": startup_lines})
                return process, output_thread, base_url
        except queue.Empty:
            if process.poll() is not None:
                break

    stop_server(process)
    output_thread.join(timeout=2)
    save_json(
        artifact_dir / "server-status.json",
        {"exit_code": process.poll(), "startup_lines": startup_lines},
    )
    raise RuntimeError("Logloom server did not start; see server.log and server-status.json")


def run_browser(base_url: str, artifact_dir: Path, timeout: float) -> None:
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("Playwright Python package is required; browser downloads are not attempted") from error

    console_errors: list[str] = []
    page_errors: list[str] = []
    server_errors: list[str] = []
    timeout_ms = int(timeout * 1000)
    screenshot_path = artifact_dir / "browser-result-context.png"
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            page = browser.new_page(viewport={"width": 1440, "height": 1000})
            page.set_default_timeout(timeout_ms)
            page.on("console", lambda message: console_errors.append(message.text) if message.type == "error" else None)
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on(
                "response",
                lambda response: server_errors.append(f"{response.status} {response.url}")
                if response.status >= 500
                else None,
            )
            page.route("**/favicon.ico", lambda route: route.fulfill(status=204, body=""))
            page.goto(base_url, wait_until="domcontentloaded", timeout=timeout_ms)
            expect(page.locator("#tail-button")).to_have_attribute("aria-pressed", "true")

            query = page.locator("#query-input")
            query.fill("BROWSER_TARGET")
            cards = page.locator("#results-list .log-card")
            expect(cards).to_have_count(2)
            card = cards.nth(0)
            expect(card.locator(".log-message")).to_contain_text("BROWSER_TARGET")
            expect(card.locator(".log-source")).to_have_text("service.log")
            expect(card.locator(".log-line")).to_have_text("#3")
            card.locator(".expand-hint").click()
            expect(card.locator(".log-row")).to_have_attribute("aria-expanded", "true")
            expect(card.locator(".result-context-heading")).to_be_visible()
            expect(card.locator(".result-context-heading > div > span")).to_have_text("来源文件：service.log")
            expect(card.locator(".result-context-heading")).to_contain_text("匹配行：第 3 行")
            expect(card.locator(".result-context-number")).to_have_text(
                [f"第 {number} 行" for number in range(1, len(SERVICE_LINES) + 1)]
            )
            expect(card.locator(".result-context-raw")).to_have_text(SERVICE_LINES)
            expect(card.locator(".result-context-line.is-match")).to_have_count(1)
            expect(card.locator(".result-context-line.is-match .result-context-raw")).to_have_text(
                SERVICE_LINES[2]
            )
            screenshot_path.parent.mkdir(parents=True, exist_ok=True)
            card.screenshot(path=screenshot_path)

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    f"browser errors: console={console_errors}, page={page_errors}, HTTP 5xx={server_errors}"
                )
        finally:
            save_json(
                artifact_dir / "browser-errors.json",
                {"console": console_errors, "page": page_errors, "http_5xx": server_errors},
            )
            browser.close()


def main() -> int:
    args = parse_args()
    artifact_dir = create_artifact_dir(args.artifact_dir)
    print(f"Evidence directory: {artifact_dir}")
    input_dir = artifact_dir / "inputs"
    input_dir.mkdir(parents=True, exist_ok=True)
    try:
        binary = resolve_binary(args)
        save_json(artifact_dir / "run.json", {"binary": str(binary), "timeout_seconds": args.timeout})
        write_fixtures(input_dir)
        check_cli(binary, input_dir, artifact_dir)

        process: subprocess.Popen[str] | None = None
        output_thread: threading.Thread | None = None
        try:
            process, output_thread, base_url = start_server(binary, input_dir, artifact_dir, args.timeout)
            run_browser(base_url, artifact_dir, args.timeout)
        finally:
            stop_server(process)
            if output_thread is not None:
                output_thread.join(timeout=2)
            if process is not None:
                save_json(artifact_dir / "server-status.json", {"exit_code": process.poll()})
    except Exception as error:
        save_json(artifact_dir / "failure.json", {"error": f"{type(error).__name__}: {error}"})
        print(f"Match-context smoke check failed: {error}", file=sys.stderr)
        print(f"Evidence directory: {artifact_dir}", file=sys.stderr)
        return 1

    print("Match-context smoke check passed: CLI filtering, deduplication, bounds, source isolation, and browser rendering.")
    print(f"Screenshot: {artifact_dir / 'browser-result-context.png'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
