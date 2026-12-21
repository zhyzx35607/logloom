#!/usr/bin/env python3
"""Build Logloom and capture real-browser request-context timeline evidence."""

from __future__ import annotations

import argparse
import json
import os
import queue
import re
import subprocess
import sys
import threading
import time
import traceback
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import urlsplit, urlunsplit


ROOT = Path(__file__).resolve().parents[1]
REQUEST_ID = "smoke-req-context-20261221-17"
ANCHOR_MARKER = "REQUEST_CONTEXT_ANCHOR"
DOWNLOAD_NAME = f"请求上下文-{REQUEST_ID}.md"


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output-dir",
        type=Path,
        required=True,
        help="directory for synthetic fixtures, screenshots, download, and logs",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=25.0,
        help="startup and browser timeout in seconds",
    )
    return parser.parse_args()


def log(message: str, smoke_log) -> None:
    timestamp = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    line = f"[{timestamp}] {message}"
    print(line, flush=True)
    smoke_log.write(line + "\n")
    smoke_log.flush()


def markdown_escape(value: str) -> str:
    return re.sub(r"([\\`*_{}\[\]()#+\-.!|>])", r"\\\1", value)


def target_directory() -> Path:
    configured = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    return configured if configured.is_absolute() else ROOT / configured


def make_fixtures(output_dir: Path) -> tuple[dict[str, Path], dict[str, list[str]]]:
    fixtures = {
        "api.jsonl": [
            {
                "timestamp": "2026-12-21T10:00:04Z",
                "level": "INFO",
                "request_id": REQUEST_ID,
                "service": "gateway",
                "message": "API_LATE_MARKER",
            },
            {
                "timestamp": "2026-12-21T10:00:02Z",
                "level": "INFO",
                "request_id": REQUEST_ID,
                "service": "gateway",
                "message": "API_TIED_MARKER",
            },
            {
                "level": "WARN",
                "request_id": REQUEST_ID,
                "service": "gateway",
                "message": "UNDATED_MARKER",
            },
            {
                "timestamp": "2026-12-21T10:00:09Z",
                "level": "ERROR",
                "request_id": REQUEST_ID,
                "service": "gateway",
                "message": f"{ANCHOR_MARKER} diagnostic target",
            },
            {
                "timestamp": "2026-12-21T10:00:10Z",
                "level": "ERROR",
                "service": "gateway",
                "message": "ERROR_WITHOUT_REQUEST_ID_MARKER",
            },
            {
                "timestamp": "2026-12-21T10:00:05Z",
                "level": "INFO",
                "request_id": f"{REQUEST_ID}0",
                "service": "gateway",
                "message": "NEAR_ID_MARKER must stay separate",
            },
        ],
        "worker.jsonl": [
            {
                "timestamp": "2026-12-21T10:00:01Z",
                "level": "INFO",
                "request_id": REQUEST_ID,
                "service": "orders",
                "message": "WORKER_EARLY_MARKER",
            },
            {
                "timestamp": "2026-12-21T10:00:02Z",
                "level": "WARN",
                "request_id": REQUEST_ID,
                "service": "orders",
                "message": "WORKER_TIED_MARKER",
            },
            {
                "timestamp": "2026-12-21T10:00:12Z",
                "level": "INFO",
                "request_id": REQUEST_ID,
                "service": "orders",
                "message": "WORKER_LATE_MARKER",
            },
        ],
        "unloaded.jsonl": [
            {
                "timestamp": "2026-12-21T10:00:03Z",
                "level": "ERROR",
                "request_id": REQUEST_ID,
                "service": "unloaded-fixture",
                "message": "UNLOADED_FIXTURE_MARKER must not appear",
            }
        ],
    }

    paths: dict[str, Path] = {}
    raw_lines: dict[str, list[str]] = {}
    for name, entries in fixtures.items():
        path = output_dir / name
        lines = [json.dumps(entry, ensure_ascii=False) for entry in entries]
        path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        paths[name] = path
        raw_lines[name] = lines
    return paths, raw_lines


def build_release(build_log_path: Path) -> Path:
    command = ["cargo", "build", "--release", "--locked", "--bin", "logloom"]
    with build_log_path.open("w", encoding="utf-8") as build_log:
        build_log.write(f"$ {' '.join(command)}\n")
        build_log.flush()
        result = subprocess.run(
            command,
            cwd=ROOT,
            stdout=build_log,
            stderr=subprocess.STDOUT,
            check=False,
        )
        build_log.write(f"\nBuild exit code: {result.returncode}\n")
        build_log.flush()
    if result.returncode != 0:
        raise RuntimeError(f"release build failed with exit code {result.returncode}")

    binary_name = "logloom.exe" if os.name == "nt" else "logloom"
    binary = target_directory() / "release" / binary_name
    if not binary.is_file() or (os.name != "nt" and not os.access(binary, os.X_OK)):
        raise FileNotFoundError(f"release binary is missing or not executable: {binary}")
    return binary.resolve()


def read_server_output(process: subprocess.Popen[str], server_log_path: Path, output: queue.Queue[str]) -> None:
    with server_log_path.open("a", encoding="utf-8") as server_log:
        assert process.stdout is not None
        for line in process.stdout:
            server_log.write(line)
            server_log.flush()
            output.put(line.rstrip())


def start_server(
    binary: Path,
    output_dir: Path,
    server_log_path: Path,
    timeout: float,
) -> tuple[subprocess.Popen[str], str, threading.Thread]:
    command = [str(binary), "api.jsonl", "worker.jsonl", "--no-open"]
    with server_log_path.open("w", encoding="utf-8") as server_log:
        server_log.write(f"$ (cd {output_dir} && {' '.join(command)})\n")
        server_log.flush()

    process = subprocess.Popen(
        command,
        cwd=output_dir,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        encoding="utf-8",
        errors="replace",
        bufsize=1,
    )
    lines: queue.Queue[str] = queue.Queue()
    reader = threading.Thread(
        target=read_server_output,
        args=(process, server_log_path, lines),
        daemon=True,
    )
    reader.start()

    startup_lines: list[str] = []
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            line = lines.get(timeout=0.1)
        except queue.Empty:
            if process.poll() is not None:
                break
            continue
        startup_lines.append(line)
        match = re.search(r"https?://127\.0\.0\.1:\d+(?:/[^\s]*)?", line)
        if match:
            parsed = urlsplit(match.group(0))
            base_url = urlunsplit((parsed.scheme, parsed.netloc, parsed.path.rstrip("/"), "", ""))
            return process, base_url, reader

    stop_server(process, reader, server_log_path)
    raise RuntimeError("local server did not start:\n" + "\n".join(startup_lines))


def stop_server(
    process: subprocess.Popen[str] | None,
    reader: threading.Thread | None,
    server_log_path: Path,
) -> None:
    if process is None:
        return
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)
    if reader is not None:
        reader.join(timeout=5)
    with server_log_path.open("a", encoding="utf-8") as server_log:
        server_log.write(f"\nServer exit code: {process.returncode}\n")


def expected_context_rows(raw_lines: dict[str, list[str]]) -> list[tuple[str, int, str]]:
    return [
        ("worker.jsonl", 1, raw_lines["worker.jsonl"][0]),
        ("api.jsonl", 2, raw_lines["api.jsonl"][1]),
        ("worker.jsonl", 2, raw_lines["worker.jsonl"][1]),
        ("api.jsonl", 1, raw_lines["api.jsonl"][0]),
        ("api.jsonl", 4, raw_lines["api.jsonl"][3]),
        ("worker.jsonl", 3, raw_lines["worker.jsonl"][2]),
        ("api.jsonl", 3, raw_lines["api.jsonl"][2]),
    ]


def verify_browser(
    base_url: str,
    output_dir: Path,
    raw_lines: dict[str, list[str]],
    timeout: float,
    smoke_log,
) -> None:
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("Python Playwright is required for this smoke test") from error

    screenshots_dir = output_dir / "screenshots"
    screenshots_dir.mkdir(parents=True, exist_ok=True)
    console_errors: list[str] = []
    page_errors: list[str] = []
    server_errors: list[str] = []
    expected_rows = expected_context_rows(raw_lines)

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            page = browser.new_page(viewport={"width": 1440, "height": 1100})
            page.set_default_timeout(timeout * 1000)
            page.on(
                "console",
                lambda message: console_errors.append(message.text) if message.type == "error" else None,
            )
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on(
                "response",
                lambda response: server_errors.append(f"{response.status} {response.url}")
                if response.status >= 500
                else None,
            )
            page.route("**/favicon.ico", lambda route: route.fulfill(status=204, body=""))
            page.goto(base_url, wait_until="domcontentloaded", timeout=timeout * 1000)

            source_items = page.locator("#source-list .source-item")
            expect(source_items).to_have_count(2)
            source_names = source_items.locator(".source-name").all_text_contents()
            if source_names != ["api.jsonl", "worker.jsonl"]:
                raise AssertionError(f"loaded source list is incorrect: {source_names}")
            unloaded_fixture = json.loads(
                (output_dir / "unloaded.jsonl").read_text(encoding="utf-8").splitlines()[0]
            )
            if (
                unloaded_fixture.get("request_id") != REQUEST_ID
                or "UNLOADED_FIXTURE_MARKER" not in unloaded_fixture.get("message", "")
            ):
                raise AssertionError("unloaded fixture does not contain the matching request ID and marker")

            page.locator("#query-input").fill(ANCHOR_MARKER)
            cards = page.locator("#results-list .log-card")
            expect(cards).to_have_count(1)
            card = cards.first
            expect(card.locator(".level-badge")).to_have_text("ERROR")
            page.screenshot(path=str(screenshots_dir / "error-search-result.png"), full_page=True)

            card.locator(".expand-hint").click()
            expect(card.locator(".log-details")).to_be_visible()
            context_link = card.locator(
                f'[data-testid="request-context-link"]'
                f'[data-request-context-kind="request_id"]'
                f'[data-request-context-id="{REQUEST_ID}"]'
            )
            expect(context_link).to_be_visible()
            card.screenshot(path=str(screenshots_dir / "expanded-error-action.png"))
            context_link.click()

            context = page.get_by_test_id("request-context-view")
            expect(context.locator("h2")).to_have_text(f"request_id={REQUEST_ID}")
            expect(context.locator(".request-context-heading p")).to_contain_text(
                "按日志时间排序；同一时间按来源和行号排列，无时间记录置后"
            )
            expect(context.locator(".request-context-heading p")).to_contain_text(
                f"找到 {len(expected_rows)} 条匹配记录"
            )
            entries = context.get_by_test_id("request-context-entry")
            expect(entries).to_have_count(len(expected_rows))
            expected_locations = [f"{source} · 第 {line_number} 行" for source, line_number, _ in expected_rows]
            actual_locations = entries.locator(".request-context-location").all_text_contents()
            actual_times = entries.locator(".request-context-time").all_text_contents()
            actual_raw = entries.locator(".request-context-raw").all_text_contents()
            if actual_locations != expected_locations:
                raise AssertionError(f"request-context sources, line numbers, or ordering differ: {actual_locations}")
            if any(not timestamp for timestamp in actual_times[:-1]) or actual_times[-1]:
                raise AssertionError(f"request-context undated row is not displayed separately at the end: {actual_times}")
            if actual_raw != [raw for _, _, raw in expected_rows]:
                raise AssertionError("request-context raw rows differ from the fixture lines")
            forbidden_markers = (
                "NEAR_ID_MARKER",
                "UNLOADED_FIXTURE_MARKER",
                "ERROR_WITHOUT_REQUEST_ID_MARKER",
            )
            if any(marker in "\n".join(actual_raw) for marker in forbidden_markers):
                raise AssertionError("near-ID, unloaded, or no-request-ID row entered request context")
            page.screenshot(path=str(screenshots_dir / "request-context-timeline.png"), full_page=True)
            log("Browser verified exact cross-file matches, tied timestamp order, undated row, and excluded rows.", smoke_log)

            with page.expect_download(timeout=timeout * 1000) as download_info:
                context.get_by_test_id("request-context-download").click()
            download = download_info.value
            if download.suggested_filename != DOWNLOAD_NAME:
                raise AssertionError(f"request-context download name is incorrect: {download.suggested_filename}")

            download_path = output_dir / DOWNLOAD_NAME
            download.save_as(str(download_path))
            markdown = download_path.read_text(encoding="utf-8")
            if (
                f"- 标识字段：request\\_id" not in markdown
                or f"- 标识值：{REQUEST_ID}" not in markdown
                or "按日志时间排序；同一时间按来源和行号排列，无时间记录置后" not in markdown
            ):
                raise AssertionError("request-context Markdown lacks its identifier or ordering details")
            for index, (source, line_number, raw) in enumerate(expected_rows, start=1):
                heading = f"## 记录 {index}\n\n"
                if heading not in markdown:
                    raise AssertionError(f"request-context Markdown is missing record {index}")
                section = markdown.split(heading, 1)[1].split("\n## 记录 ", 1)[0]
                if (
                    f"- 来源：{markdown_escape(source)}" not in section
                    or f"- 原始行号：{line_number}" not in section
                ):
                    raise AssertionError(f"request-context Markdown lacks location {source}:{line_number}")
                if raw not in section or markdown.count(raw) != 1:
                    raise AssertionError(f"request-context Markdown does not contain exactly one copy of {source}:{line_number}")
                if index == len(expected_rows) and "- 时间：无时间戳" not in section:
                    raise AssertionError("request-context Markdown does not label the undated row separately")
            ordered_positions = [markdown.index(raw) for _, _, raw in expected_rows]
            if ordered_positions != sorted(ordered_positions):
                raise AssertionError("request-context Markdown row order differs from the displayed timeline")
            if any(marker in markdown for marker in forbidden_markers):
                raise AssertionError("request-context Markdown includes a near-ID, unloaded, or no-request-ID row")
            log(
                f"Downloaded UTF-8 request context {DOWNLOAD_NAME} with matching ID, source lines, and timeline order.",
                smoke_log,
            )

            context.get_by_test_id("request-context-return").click()
            expect(context).to_be_hidden()
            expect(card).to_be_visible()
            page.locator("#query-input").fill("ERROR_WITHOUT_REQUEST_ID_MARKER")
            expect(cards).to_have_count(1)
            no_id_card = cards.first
            expect(no_id_card.locator(".level-badge")).to_have_text("ERROR")
            unavailable_hint = no_id_card.get_by_test_id("request-context-unavailable")
            expect(unavailable_hint).to_be_visible()
            expect(unavailable_hint).to_contain_text("未解析出 request_id 或 trace_id")
            expect(no_id_card.get_by_test_id("request-context-link")).to_have_count(0)
            page.screenshot(path=str(screenshots_dir / "error-without-request-id.png"), full_page=True)
            log("Browser verified that an error without a request ID explains why context is unavailable.", smoke_log)

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    f"browser errors detected: console={console_errors}, page={page_errors}, HTTP 5xx={server_errors}"
                )
            log("Browser console, page, and HTTP 5xx checks passed.", smoke_log)
        except Exception:
            try:
                page.screenshot(path=str(screenshots_dir / "failure.png"), full_page=True)
            except Exception:
                pass
            raise
        finally:
            browser.close()


def main() -> int:
    args = parse_args()
    if args.timeout <= 0:
        raise ValueError("--timeout must be positive")

    output_dir = args.output_dir.expanduser().resolve()
    output_dir.mkdir(parents=True, exist_ok=True)
    smoke_log_path = output_dir / "smoke.log"
    server_log_path = output_dir / "server.log"

    with smoke_log_path.open("w", encoding="utf-8") as smoke_log:
        process: subprocess.Popen[str] | None = None
        reader: threading.Thread | None = None
        try:
            log(f"Evidence directory: {output_dir}", smoke_log)
            fixture_paths, raw_lines = make_fixtures(output_dir)
            log(
                "Created api.jsonl, worker.jsonl, and unloaded.jsonl with UTF-8 synthetic records.",
                smoke_log,
            )
            log("Building the release binary with cargo build --release --locked --bin logloom.", smoke_log)
            binary = build_release(output_dir / "build.log")
            log(f"Release binary: {binary}", smoke_log)
            if [fixture_paths[name].name for name in ("api.jsonl", "worker.jsonl")] != [
                "api.jsonl",
                "worker.jsonl",
            ]:
                raise AssertionError("loaded fixture paths are not stable relative filenames")

            process, base_url, reader = start_server(binary, output_dir, server_log_path, args.timeout)
            log(f"Local service started at {base_url} with only api.jsonl and worker.jsonl.", smoke_log)
            verify_browser(base_url, output_dir, raw_lines, args.timeout, smoke_log)
            log("Request-context timeline smoke passed.", smoke_log)
            return_code = 0
        except Exception as error:
            log(f"Request-context timeline smoke failed: {error}", smoke_log)
            smoke_log.write(traceback.format_exc() + "\n")
            smoke_log.flush()
            print(traceback.format_exc(), file=sys.stderr)
            return_code = 1
        finally:
            stop_server(process, reader, server_log_path)
            if process is not None:
                log(f"Local service stopped with exit code {process.returncode}.", smoke_log)
            log(f"Evidence files are in {output_dir}.", smoke_log)
    return return_code


if __name__ == "__main__":
    raise SystemExit(main())
