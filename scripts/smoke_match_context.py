#!/usr/bin/env python3
"""在不构建 Logloom 的情况下检查 CLI 与浏览器匹配上下文。"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import queue
import re
import shutil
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
    "2026-12-16T10:00:03Z ERROR BROWSER_TARGET OVERLAP_HIT alpha",
    "2026-12-16T10:00:04Z ERROR BROWSER_TARGET OVERLAP_HIT beta",
    "2026-12-16T10:00:05Z INFO SERVICE_CONTEXT_AFTER",
    "2026-12-16T10:00:06Z INFO SERVICE_TAIL_CONTEXT",
    "2026-12-16T10:00:07Z ERROR BOUNDARY_HIT",
]
WORKER_LINES = [
    "2026-12-16T10:00:08Z INFO WORKER_SOURCE_BOUNDARY_SENTINEL",
    "2026-12-16T10:00:09Z INFO BROWSER_TARGET WORKER_CONTEXT_BEFORE",
    "2026-12-16T10:00:10Z ERROR BOUNDARY_HIT",
    "2026-12-16T10:00:11Z INFO WORKER_TAIL_MATCH",
]
EXCEPTION_LINES = [
    "2026-12-16T10:01:00Z INFO request_id=smoke-request EXCEPTION_CONTEXT_BEFORE",
    "Traceback (most recent call last):",
    '  File "worker.py", line 41, in process',
    '    raise ValueError("synthetic context smoke")',
    "ValueError: synthetic context smoke",
    "2026-12-16T10:01:02Z INFO request_id=smoke-request EXCEPTION_CONTEXT_AFTER",
]
REPEATED_LINE = "2026-12-16T10:02:00Z INFO REPEATED_TOKEN exact repeated text"
DUPLICATE_LINES = [
    "2026-12-16T10:02:00Z INFO DUPLICATE_CONTEXT_BEFORE",
    REPEATED_LINE,
    "",
    REPEATED_LINE,
    "2026-12-16T10:02:04Z INFO DUPLICATE_CONTEXT_AFTER",
]
MIRROR_LINES = [
    "2026-12-16T10:03:00Z INFO MIRROR_CONTEXT_BEFORE",
    REPEATED_LINE,
    "2026-12-16T10:03:02Z INFO MIRROR_CONTEXT_AFTER",
]
STDIN_FILE_LINES = [
    "2026-12-16T10:04:00Z INFO FILE_CONTEXT_BEFORE",
    "2026-12-16T10:04:01Z ERROR COLLISION_TARGET FILE_HIT",
    "2026-12-16T10:04:02Z INFO FILE_CONTEXT_AFTER",
]
STDIN_PIPE_LINES = [
    "2026-12-16T10:05:00Z INFO PIPE_CONTEXT_BEFORE",
    "2026-12-16T10:05:01Z ERROR COLLISION_TARGET PIPE_HIT",
    "2026-12-16T10:05:02Z INFO PIPE_CONTEXT_AFTER",
]
FIXTURES = {
    "service.log": SERVICE_LINES,
    "worker.log": WORKER_LINES,
    "exception.log": EXCEPTION_LINES,
    "duplicates.log": DUPLICATE_LINES,
    "mirror.log": MIRROR_LINES,
    "stdin": STDIN_FILE_LINES,
}
EXCEPTION_SUMMARY = "ValueError: synthetic context smoke"
URL_PATTERN = re.compile(r"https?://(?:127\.0\.0\.1|localhost):\d+[^\s]*")


class SmokeFailure(Exception):
    def __init__(self, check_name: str):
        super().__init__(check_name)
        self.check_name = check_name


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="Logloom 可执行文件")
    parser.add_argument("--binary", "--bin", dest="binary_option", type=Path, help="Logloom 可执行文件")
    parser.add_argument("--artifact-dir", type=Path, help="证据目录；默认保存在 TMPDIR")
    parser.add_argument("--timeout", type=float, default=25.0, help="服务与浏览器超时秒数")
    args = parser.parse_args()
    if args.binary is not None and args.binary_option is not None:
        parser.error("二进制路径只能通过位置参数或 --binary/--bin 指定一次")
    if args.timeout <= 0:
        parser.error("--timeout 必须大于零")
    return args


def create_artifact_dir(configured: Path | None) -> Path:
    if configured is None:
        return Path(tempfile.mkdtemp(prefix="logloom-match-context-", dir=os.environ.get("TMPDIR") or None))
    directory = configured if configured.is_absolute() else ROOT / configured
    directory.mkdir(parents=True, exist_ok=True)
    return directory.resolve()


def resolve_binary(args: argparse.Namespace) -> Path:
    configured = args.binary_option or args.binary
    if configured is None:
        value = os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN")
        if value:
            configured = Path(value)
        else:
            target = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
            if not target.is_absolute():
                target = ROOT / target
            configured = target / "release" / ("logloom.exe" if os.name == "nt" else "logloom")
    candidate = configured.expanduser()
    if not candidate.is_absolute():
        candidate = Path.cwd() / candidate
    candidate = candidate.resolve()
    if not candidate.is_file() or not os.access(candidate, os.X_OK):
        raise SmokeFailure("binary.executable")
    return candidate


def relative_binary(binary: Path) -> str:
    try:
        return binary.relative_to(ROOT).as_posix()
    except ValueError:
        return binary.name


def save_json(path: Path, value: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def sanitize_text(value: str, binary: Path, runtime_dir: Path, artifact_dir: Path) -> str:
    for path, replacement in (
        (str(binary), relative_binary(binary)),
        (str(runtime_dir), "runtime"),
        (str(artifact_dir), "artifacts"),
    ):
        value = value.replace(path, replacement)
    return URL_PATTERN.sub("<本地服务地址>", value)


def write_fixtures(runtime_dir: Path) -> None:
    runtime_dir.mkdir(parents=True, exist_ok=True)
    for name, lines in FIXTURES.items():
        (runtime_dir / name).write_text("\n".join(lines) + "\n", encoding="utf-8")


def input_hashes(runtime_dir: Path) -> dict[str, str]:
    return {
        name: hashlib.sha256((runtime_dir / name).read_bytes()).hexdigest()
        for name in FIXTURES
    }


def expected_rows(source: str, lines: list[str], first: int, last: int, matched: set[int]) -> list[str]:
    return [
        f"{source}:{number}: {'>' if number in matched else ' '} {lines[number - 1]}"
        for number in range(first, last + 1)
    ]


def source_rows(output: str, sources: set[str]) -> list[str]:
    return [line for line in output.splitlines() if any(line.startswith(f"{source}:") for source in sources)]


def run_cli_case(
    binary: Path,
    runtime_dir: Path,
    artifact_dir: Path,
    label: str,
    arguments: list[str],
    expected: list[str],
    sources: set[str],
    stdin_input: str | None = None,
) -> None:
    command = [str(binary), *arguments]
    result = subprocess.run(
        command,
        cwd=runtime_dir,
        capture_output=True,
        text=True,
        input=stdin_input,
        check=False,
    )
    actual = source_rows(result.stdout, sources)
    passed = result.returncode == 0 and actual == expected
    sanitized_argv = [relative_binary(binary), *arguments]
    save_json(
        artifact_dir / "cli" / f"{label}.json",
        {
            "argv": sanitized_argv,
            "cwd": "runtime",
            "exit_code": result.returncode,
            "stdout": sanitize_text(result.stdout, binary, runtime_dir, artifact_dir),
            "stderr": sanitize_text(result.stderr, binary, runtime_dir, artifact_dir),
            "comparison": {"expected": expected, "actual": actual, "passed": passed},
        },
    )
    if not passed:
        raise SmokeFailure(f"cli.{label}")


def check_cli(binary: Path, runtime_dir: Path, artifact_dir: Path) -> None:
    cases = [
        (
            "default-matches",
            ["--query", "OVERLAP_HIT", "service.log", "worker.log"],
            [f"service.log:3: {SERVICE_LINES[2]}", f"service.log:4: {SERVICE_LINES[3]}"],
            {"service.log", "worker.log"},
        ),
        (
            "merged-context",
            ["--query", "OVERLAP_HIT", "--before-context", "1", "--after-context", "1", "service.log", "worker.log"],
            expected_rows("service.log", SERVICE_LINES, 2, 5, {3, 4}),
            {"service.log", "worker.log"},
        ),
        (
            "head-boundary",
            ["--query", "HEAD_MATCH", "--before-context", "2", "--after-context", "2", "service.log"],
            expected_rows("service.log", SERVICE_LINES, 1, 3, {1}),
            {"service.log"},
        ),
        (
            "tail-boundary",
            ["--query", "WORKER_TAIL_MATCH", "--before-context", "2", "--after-context", "2", "worker.log"],
            expected_rows("worker.log", WORKER_LINES, 2, 4, {4}),
            {"worker.log"},
        ),
        (
            "source-isolation",
            ["--query", "BOUNDARY_HIT", "--before-context", "1", "--after-context", "1", "--level", "ERROR", "service.log", "worker.log"],
            expected_rows("service.log", SERVICE_LINES, 6, 7, {7})
            + expected_rows("worker.log", WORKER_LINES, 2, 4, {3}),
            {"service.log", "worker.log"},
        ),
        (
            "repeated-positions-and-blank-line",
            ["--query", "REPEATED_TOKEN", "--before-context", "1", "--after-context", "1", "duplicates.log", "mirror.log"],
            expected_rows("duplicates.log", DUPLICATE_LINES, 1, 5, {2, 4})
            + expected_rows("mirror.log", MIRROR_LINES, 1, 3, {2}),
            {"duplicates.log", "mirror.log"},
        ),
        (
            "exception-stack-context",
            ["--query", "ValueError", "--before-context", "2", "--after-context", "1", "exception.log"],
            expected_rows("exception.log", EXCEPTION_LINES, 2, 6, {4, 5}),
            {"exception.log"},
        ),
    ]
    for label, arguments, expected, sources in cases:
        run_cli_case(binary, runtime_dir, artifact_dir, label, arguments, expected, sources)
    run_cli_case(
        binary,
        runtime_dir,
        artifact_dir,
        "stdin-source-isolation",
        [
            "--query",
            "COLLISION_TARGET",
            "--before-context",
            "1",
            "--after-context",
            "1",
            "stdin",
            "-",
        ],
        expected_rows("stdin", STDIN_FILE_LINES, 1, 3, {2})
        + expected_rows("stdin#1", STDIN_PIPE_LINES, 1, 3, {2}),
        {"stdin", "stdin#1"},
        stdin_input="\n".join(STDIN_PIPE_LINES) + "\n",
    )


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
    binary: Path, runtime_dir: Path, artifact_dir: Path, timeout: float
) -> tuple[subprocess.Popen[str], threading.Thread, str]:
    command = [str(binary), "--follow", *FIXTURES.keys(), "--no-open"]
    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(artifact_dir / "bookmarks.json")
    environment["LOGLOOM_SAVED_SEARCHES"] = str(artifact_dir / "saved-searches.json")
    process = subprocess.Popen(
        command,
        cwd=runtime_dir,
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
    )
    url_queue: queue.Queue[str] = queue.Queue(maxsize=1)

    def drain_server_output() -> None:
        assert process.stdout is not None
        output_path = artifact_dir / "server-output.txt"
        with output_path.open("w", encoding="utf-8") as output:
            for line in process.stdout:
                output.write(sanitize_text(line, binary, runtime_dir, artifact_dir))
                output.flush()
                match = URL_PATTERN.search(line)
                if match:
                    try:
                        url_queue.put_nowait(match.group(0))
                    except queue.Full:
                        pass

    output_thread = threading.Thread(target=drain_server_output, daemon=True)
    output_thread.start()
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            url = url_queue.get(timeout=min(0.1, deadline - time.monotonic()))
            parsed = urlsplit(url)
            if not parsed.query:
                parsed = parsed._replace(query="follow=1")
            base_url = urlunsplit((parsed.scheme, parsed.netloc, parsed.path, parsed.query, ""))
            save_json(
                artifact_dir / "server-startup.json",
                {"started": True, "url": "<本地服务地址>"},
            )
            return process, output_thread, base_url
        except queue.Empty:
            if process.poll() is not None:
                break
    stop_server(process)
    output_thread.join(timeout=2)
    save_json(artifact_dir / "server-startup.json", {"started": False})
    raise SmokeFailure("server.start")


def run_browser(base_url: str, artifact_dir: Path, timeout: float, binary: Path, runtime_dir: Path) -> None:
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError:
        raise SmokeFailure("browser.playwright_available") from None

    browser_errors = {"console": [], "page": [], "http_5xx": []}
    browser_checks: dict[str, object] = {}
    browser_status = "running"
    timeout_ms = int(timeout * 1000)
    browser_executable = os.environ.get("BROWSER")
    try:
        with sync_playwright() as playwright:
            launch_options: dict[str, object] = {"headless": True, "args": ["--no-sandbox"]}
            if browser_executable:
                launch_options["executable_path"] = browser_executable
            browser = playwright.chromium.launch(**launch_options)
            try:
                page = browser.new_page(viewport={"width": 1440, "height": 1000})
                page.set_default_timeout(timeout_ms)
                page.on(
                    "console",
                    lambda message: browser_errors["console"].append(
                        sanitize_text(message.text, binary, runtime_dir, artifact_dir)
                    ) if message.type == "error" else None,
                )
                page.on(
                    "pageerror",
                    lambda error: browser_errors["page"].append(
                        sanitize_text(str(error), binary, runtime_dir, artifact_dir)
                    ),
                )
                page.on(
                    "response",
                    lambda response: browser_errors["http_5xx"].append(response.status)
                    if response.status >= 500 else None,
                )
                page.route("**/favicon.ico", lambda route: route.fulfill(status=204, body=""))
                page.goto(base_url, wait_until="domcontentloaded", timeout=timeout_ms)
                expect(page.locator("#tail-button")).to_have_attribute("aria-pressed", "true")

                level = page.locator("#level-filter")
                level.locator('option[value="ERROR"]').wait_for(state="attached")
                level.select_option("ERROR")
                query = page.locator("#query-input")
                query.fill("BROWSER_TARGET")
                cards = page.locator("#results-list .log-card")
                expect(level).to_have_value("ERROR")
                expect(cards).to_have_count(2)
                expect(cards.locator(".log-line")).to_have_text(["#3", "#4"])

                first_card = cards.nth(0)
                expect(first_card.locator(".log-source")).to_have_text("service.log")
                first_card.locator(".expand-hint").click()
                expect(first_card.locator(".log-row")).to_have_attribute("aria-expanded", "true")
                expect(first_card.locator(".result-context-heading")).to_be_visible()
                expect(first_card.locator(".result-context-heading > div > span")).to_have_text("来源文件：service.log")
                expect(first_card.locator(".result-context-heading")).to_contain_text("匹配行：第 3 行")
                expect(first_card.locator(".result-context-number")).to_have_text(
                    [f"第 {number} 行" for number in range(1, len(SERVICE_LINES) + 1)]
                )
                expect(first_card.locator(".result-context-raw")).to_have_text(SERVICE_LINES)
                expect(first_card.locator(".result-context-line.is-match .result-context-raw")).to_have_text(
                    SERVICE_LINES[2]
                )
                screenshot_dir = artifact_dir / "screenshots"
                screenshot_dir.mkdir(parents=True, exist_ok=True)
                first_card.screenshot(path=screenshot_dir / "error-match-context.png")
                browser_checks["expanded"] = {
                    "source": first_card.locator(".log-source").inner_text(),
                    "match_line": first_card.locator(".log-line").inner_text(),
                    "aria_expanded": first_card.locator(".log-row").get_attribute("aria-expanded"),
                    "context_line_count": first_card.locator(".result-context-line").count(),
                    "screenshot": "screenshots/error-match-context.png",
                }

                first_card.locator(".expand-hint").click()
                expect(first_card.locator(".log-row")).to_have_attribute("aria-expanded", "false")
                expect(first_card.locator(".result-context-heading")).to_have_count(0)
                expect(query).to_have_value("BROWSER_TARGET")
                expect(level).to_have_value("ERROR")
                expect(cards).to_have_count(2)
                first_card.screenshot(path=screenshot_dir / "error-match-context-collapsed.png")
                browser_checks["collapsed"] = {
                    "source": first_card.locator(".log-source").inner_text(),
                    "match_line": first_card.locator(".log-line").inner_text(),
                    "aria_expanded": first_card.locator(".log-row").get_attribute("aria-expanded"),
                    "context_heading_count": first_card.locator(".result-context-heading").count(),
                    "query": query.input_value(),
                    "level": level.input_value(),
                    "result_count": cards.count(),
                    "screenshot": "screenshots/error-match-context-collapsed.png",
                }

                query.fill("")
                level.select_option("")
                summary_chip = page.locator(f'[data-exception-summary="{EXCEPTION_SUMMARY}"]')
                expect(summary_chip).to_be_visible()
                summary_chip.click()
                event_cards = page.locator("#results-list .event-card")
                expect(event_cards).to_have_count(1)
                event_card = event_cards.first
                event_card.locator(".log-row").click()
                expect(event_card.locator(".log-row")).to_have_attribute("aria-expanded", "true")
                expect(event_card.locator(".event-stack-raw")).to_have_text(EXCEPTION_LINES[1:5])
                stack_numbers = event_card.locator(".event-stack-line .context-number")
                expect(stack_numbers.first).to_have_text("2")
                expect(stack_numbers.last).to_have_text("5")
                expect(event_card.locator(".event-context-before")).to_contain_text(
                    "EXCEPTION_CONTEXT_BEFORE"
                )
                expect(event_card.locator(".event-context-after")).to_contain_text(
                    "EXCEPTION_CONTEXT_AFTER"
                )
                event_card.screenshot(path=screenshot_dir / "exception-stack-context.png")
                browser_checks["exception_stack"] = {
                    "summary": EXCEPTION_SUMMARY,
                    "aria_expanded": event_card.locator(".log-row").get_attribute("aria-expanded"),
                    "stack_line_count": event_card.locator(".event-stack-line").count(),
                    "screenshot": "screenshots/exception-stack-context.png",
                }
                if any(browser_errors.values()):
                    raise SmokeFailure("browser.no_errors")
                browser_status = "passed"
            finally:
                browser.close()
    except SmokeFailure:
        browser_status = "failed"
        raise
    except Exception:
        browser_status = "failed"
        raise SmokeFailure("browser.interaction") from None
    finally:
        browser_checks["status"] = browser_status
        save_json(artifact_dir / "browser-checks.json", browser_checks)
        save_json(artifact_dir / "browser-errors.json", browser_errors)


def main() -> int:
    args = parse_args()
    try:
        artifact_dir = create_artifact_dir(args.artifact_dir)
    except Exception:
        print("匹配上下文检查失败：无法创建证据目录", file=sys.stderr)
        return 1

    runtime_dir = artifact_dir / "runtime"
    summary: dict[str, object] = {
        "status": "running",
        "checks": {},
        "input_integrity": {},
        "artifacts": [],
    }
    process: subprocess.Popen[str] | None = None
    output_thread: threading.Thread | None = None
    failure: str | None = None
    binary: Path | None = None
    try:
        binary = resolve_binary(args)
        summary["binary"] = relative_binary(binary)
        write_fixtures(runtime_dir)
        integrity = summary["input_integrity"]
        assert isinstance(integrity, dict)
        integrity["before"] = input_hashes(runtime_dir)

        check_cli(binary, runtime_dir, artifact_dir)
        integrity["after_cli"] = input_hashes(runtime_dir)
        integrity["unchanged_after_cli"] = integrity["before"] == integrity["after_cli"]
        if not integrity["unchanged_after_cli"]:
            raise SmokeFailure("integrity.cli_inputs")
        summary["checks"]["cli"] = True

        process, output_thread, base_url = start_server(binary, runtime_dir, artifact_dir, args.timeout)
        run_browser(base_url, artifact_dir, args.timeout, binary, runtime_dir)
        summary["checks"]["browser"] = True
    except SmokeFailure as error:
        failure = error.check_name
    except Exception:
        failure = "unexpected"
    finally:
        try:
            stop_server(process)
        except Exception:
            failure = failure or "server.stop"
        if output_thread is not None:
            output_thread.join(timeout=3)
        integrity = summary["input_integrity"]
        assert isinstance(integrity, dict)
        if runtime_dir.exists():
            try:
                integrity["after_run"] = input_hashes(runtime_dir)
                integrity["unchanged_after_run"] = (
                    integrity.get("before") == integrity["after_run"]
                )
            except Exception:
                integrity["after_run_error"] = True
            if integrity.get("unchanged_after_run") is False:
                failure = failure or "integrity.runtime_inputs"
            shutil.rmtree(runtime_dir, ignore_errors=True)
        summary["status"] = "failed" if failure else "passed"
        if failure:
            summary["failure_check"] = failure
        summary["artifacts"] = [
            path.relative_to(artifact_dir).as_posix()
            for path in sorted(artifact_dir.rglob("*"))
            if path.is_file() and path.name != "summary.json"
        ] + ["summary.json"]
        save_json(artifact_dir / "summary.json", summary)

    if failure:
        print(f"匹配上下文检查失败：{failure}", file=sys.stderr)
        print(f"脱敏证据目录：{artifact_dir}", file=sys.stderr)
        return 1
    print("匹配上下文检查通过：CLI 行号/上下文与浏览器 ERROR 筛选、异常堆栈均符合预期。")
    print(f"截图与脱敏证据：{artifact_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
