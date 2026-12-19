#!/usr/bin/env python3
"""Verify CLI and browser Markdown log excerpts with synthetic inputs."""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path
from urllib.parse import parse_qs, urlsplit


ROOT = Path(__file__).resolve().parents[1]
TIMEOUT = 25
QUERY = "连接超时"
LEVEL = "ERROR"
BEFORE, AFTER = 1, 2
ORDER_LOG = "订单服务.log"
WORKER_LOG = "队列任务.log"
SHARING_NOTICE = "日志可能含敏感信息，未自动脱敏，请在分享前检查。"
SHARING_CONFIRMATION = (
    "下载的诊断摘录保留原始日志（日志原文），未自动脱敏，可能包含敏感信息（密码、令牌、个人信息或内部路径）。"
    "请在分享前人工检查并按需脱敏。是否继续下载？"
)
PRIVACY_NOTICE = "摘录保留原文，未自动脱敏，分享前请检查敏感信息。"
DOWNLOAD_NAME = "logloom-diagnostic.md"
FIXTURES = {
    ORDER_LOG: (
        "2026-12-19T10:00:01Z INFO 订单服务启动",
        "2026-12-19T10:00:02Z INFO 读取配置 *测试环境*",
        "2026-12-19T10:00:03Z ERROR 连接超时 [订单 A](example) | ```重试```",
        "2026-12-19T10:00:04Z ERROR 连接超时 # 第二次尝试",
        "2026-12-19T10:00:05Z WARN > 进入退避等待",
        "2026-12-19T10:00:06Z INFO 关闭 _测试连接_",
        "2026-12-19T10:00:07Z ERROR 健康检查失败",
        "2026-12-19T10:00:08Z INFO 模拟已结束",
    ),
    WORKER_LOG: (
        "2026-12-19T10:01:01Z INFO 队列服务启动",
        "2026-12-19T10:01:02Z INFO 取出 [任务 B]",
        "2026-12-19T10:01:03Z ERROR 连接超时 <任务 B>",
        "2026-12-19T10:01:04Z WARN 延迟 & 重试",
        "2026-12-19T10:01:05Z INFO 关闭队列连接",
        "2026-12-19T10:01:06Z INFO 队列清理结束",
    ),
}
EXPECTED_LINES = {
    ORDER_LOG: ((2, False), (3, True), (4, True), (5, False), (6, False)),
    WORKER_LOG: ((2, False), (3, True), (4, False), (5, False)),
}


def resolve_binary(configured: Path | None) -> Path:
    if configured is None:
        environment_binary = os.environ.get("LOGLOOM_BINARY") or os.environ.get("LOGLOOM_BIN")
        if environment_binary:
            configured = Path(environment_binary)
        else:
            target = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
            binary_name = "logloom.exe" if os.name == "nt" else "logloom"
            configured = target / "debug" / binary_name
    binary = configured.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError(f"Logloom binary unavailable at {binary}. Run cargo build --locked or pass --bin.")
    return binary


def check_excerpt(
    path: Path,
    source_filter: str | None = None,
    forbidden_path: Path | None = None,
) -> None:
    markdown = path.read_text(encoding="utf-8")
    if forbidden_path and str(forbidden_path.resolve()) in markdown:
        raise AssertionError(f"{path.name} includes a machine-specific absolute path")
    sources = (source_filter,) if source_filter else tuple(FIXTURES)
    matched_count = sum(matched for source in sources for _, matched in EXPECTED_LINES[source])
    source_label = f"`{source_filter}`" if source_filter else "无"
    source_list = "、".join(f"`{source}`" for source in sources)
    metadata, section, excerpts = markdown.partition("\n## 日志片段\n")
    required_lines = (
        SHARING_NOTICE,
        "## 筛选条件",
        f"- 查询 `{QUERY}`",
        f"- 级别 `{LEVEL}`",
        f"- 来源筛选 {source_label}",
        "## 摘要",
        f"- 命中行数 {matched_count}",
        f"- 上下文窗口 前 {BEFORE} 行，后 {AFTER} 行",
        f"- 来源文件 {source_list}",
    )
    if not section or not metadata.startswith("# 日志诊断片段\n"):
        raise AssertionError(f"{path.name} is missing its Markdown title or excerpt section")
    for line in required_lines:
        if line not in metadata.splitlines():
            raise AssertionError(f"{path.name} is missing {line!r}")

    expected_headings = []
    expected_raw = []
    for source in sources:
        expected_headings.append(f"### 来源 `{source}`")
        for line_number, matched in EXPECTED_LINES[source]:
            kind = "命中" if matched else "上下文"
            expected_headings.append(f"#### {kind} — `{source}`:{line_number}")
            expected_raw.append(FIXTURES[source][line_number - 1])

    headings = re.findall(r"^#{3,4} .+$", excerpts, re.MULTILINE)
    if headings != expected_headings:
        raise AssertionError(f"{path.name} has incorrect source, line number, or match labels\n{headings!r}")

    blocks = re.findall(r"^(`{3,})text\n(.*?)\n\1$", excerpts, re.MULTILINE | re.DOTALL)
    if [raw for _, raw in blocks] != expected_raw:
        raise AssertionError(f"{path.name} has incorrect raw log content or order")
    for fence, raw in blocks:
        if fence in raw:
            raise AssertionError(f"{path.name} has a code fence that can be closed by its raw log content")
    for source, lines in FIXTURES.items():
        if source not in sources and source in excerpts:
            raise AssertionError(f"{path.name} includes unselected source {source}")
        for raw in lines:
            if markdown.count(raw) != expected_raw.count(raw):
                raise AssertionError(f"{path.name} duplicated or exported an unexpected raw line\n{raw!r}")


def run_cli(binary: Path, inputs: Path, artifacts: Path) -> Path:
    filename = "cli-excerpt.md"
    result = subprocess.run(
        [
            str(binary), "diagnostic-export", *FIXTURES, "--output", filename,
            "--query", QUERY, "--level", LEVEL, "--before", str(BEFORE), "--after", str(AFTER),
        ],
        cwd=inputs,
        capture_output=True,
        encoding="utf-8",
        timeout=TIMEOUT,
        check=False,
    )
    (artifacts / "cli.log").write_text(result.stdout + result.stderr, encoding="utf-8")
    if result.returncode:
        raise AssertionError(f"CLI diagnostic export failed with exit code {result.returncode}. See cli.log.")
    output = artifacts / filename
    shutil.copyfile(inputs / filename, output)
    check_excerpt(output, forbidden_path=inputs.resolve())
    if SHARING_NOTICE not in result.stderr:
        raise AssertionError("CLI stderr is missing the sharing notice. See cli.log.")
    return output


@contextmanager
def serve_logs(binary: Path, inputs: Path):
    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = "bookmarks.json"
    environment["LOGLOOM_SAVED_SEARCHES"] = "saved-searches.json"
    startup = inputs / "server.log"
    with startup.open("w", encoding="utf-8") as output, subprocess.Popen(
        [str(binary), *FIXTURES, "--no-open"],
        cwd=inputs,
        env=environment,
        stdout=output,
        stderr=subprocess.STDOUT,
    ) as server:
        try:
            deadline = time.monotonic() + TIMEOUT
            while time.monotonic() < deadline and server.poll() is None:
                match = re.search(r"http://127\.0\.0\.1:\d+/", startup.read_text(encoding="utf-8"))
                if match:
                    yield match.group(0)
                    return
                time.sleep(0.05)
            raise RuntimeError(f"Logloom server failed to start\n{startup.read_text(encoding='utf-8')}")
        finally:
            if server.poll() is None:
                server.terminate()
                try:
                    server.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    server.kill()
                    server.wait(timeout=4)


def run_browser(base_url: str, artifacts: Path, cli_output: Path, inputs: Path) -> None:
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("Python Playwright and its Chromium browser are required") from error

    executable = os.environ.get("BROWSER")
    if executable:
        executable = shutil.which(executable)
        if not executable:
            raise FileNotFoundError("BROWSER must name an executable Chromium browser")

    console_errors = []
    page_errors = []
    server_errors = []
    client_errors = []
    export_queries = []
    downloads = []
    confirmations = []
    accept_export = False

    def record_request(request):
        url = urlsplit(request.url)
        if url.path == "/api/diagnostic-export":
            export_queries.append(parse_qs(url.query))

    def respond_to_confirmation(dialog):
        confirmations.append((dialog.type, dialog.message))
        if accept_export:
            dialog.accept()
        else:
            dialog.dismiss()

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, executable_path=executable)
        try:
            page = browser.new_page(accept_downloads=True, viewport={"width": 1440, "height": 1000})
            page.set_default_timeout(TIMEOUT * 1000)
            page.on("request", record_request)
            page.on("download", lambda download: downloads.append(download.suggested_filename))
            page.on("dialog", respond_to_confirmation)
            page.route("**/favicon.ico", lambda route: route.fulfill(status=204, body=""))
            page.on(
                "console",
                lambda message: console_errors.append(f"{message.text} ({message.location})")
                if message.type == "error"
                else None,
            )
            page.on("pageerror", lambda error: page_errors.append(str(error)))
            page.on(
                "response",
                lambda response: server_errors.append(f"{response.status} {response.url}")
                if response.status >= 500
                else None,
            )
            page.on(
                "response",
                lambda response: client_errors.append(f"{response.status} {response.url}")
                if 400 <= response.status < 500
                else None,
            )
            page.goto(base_url, wait_until="domcontentloaded")
            page.locator("#query-input").fill(QUERY)
            page.locator("#level-filter").select_option(LEVEL)
            page.locator("#export-before").fill(str(BEFORE))
            page.locator("#export-after").fill(str(AFTER))
            cards = page.locator("#results-list .log-card")
            expect(cards).to_have_count(3)

            privacy_notice = page.locator("#export-privacy-notice")
            expect(privacy_notice).to_have_text(PRIVACY_NOTICE)
            page.screenshot(path=artifacts / "browser.png")
            export = page.locator("#export-button")
            export.click()
            if len(confirmations) != 1 or export_queries or downloads:
                raise AssertionError("Canceling the sharing confirmation initiated an export or skipped confirmation")
            accept_export = True
            with page.expect_download() as all_sources:
                export.click()
            all_sources_path = artifacts / "browser-all-sources.md"
            all_sources.value.save_as(all_sources_path)
            check_excerpt(all_sources_path, forbidden_path=inputs.resolve())
            if all_sources_path.read_bytes() != cli_output.read_bytes():
                raise AssertionError("CLI and browser excerpts differ for the same filters and window")

            page.locator("#source-filter").select_option(ORDER_LOG)
            expect(cards.locator(".log-source")).to_have_text([ORDER_LOG, ORDER_LOG])
            with page.expect_download() as filtered_source:
                export.click()
            filtered_source_path = artifacts / "browser-filtered-source.md"
            filtered_source.value.save_as(filtered_source_path)
            check_excerpt(
                filtered_source_path,
                source_filter=ORDER_LOG,
                forbidden_path=inputs.resolve(),
            )
            query = {"q": [QUERY], "level": [LEVEL], "before": [str(BEFORE)], "after": [str(AFTER)]}
            if export_queries != [query, {**query, "source": [ORDER_LOG]}]:
                raise AssertionError(f"Browser export requests carried unexpected filters\n{export_queries!r}")
            if downloads != [DOWNLOAD_NAME, DOWNLOAD_NAME]:
                raise AssertionError(f"Browser emitted unexpected downloads\n{downloads!r}")
            if len(confirmations) != 3 or any(
                kind != "confirm" or message != SHARING_CONFIRMATION
                for kind, message in confirmations
            ):
                raise AssertionError(f"Browser confirmation is missing the sharing guidance\n{confirmations!r}")
            if console_errors or page_errors or client_errors or server_errors:
                raise AssertionError(
                    f"Browser errors\nConsole {console_errors}\nPage {page_errors}\n"
                    f"HTTP 4xx {client_errors}\nHTTP 5xx {server_errors}"
                )
        finally:
            browser.close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", "--binary", type=Path, help="built Logloom executable")
    parser.add_argument("--artifact-dir", type=Path, help="directory for Markdown excerpts, run log, and screenshot")
    args = parser.parse_args()
    artifacts = (
        args.artifact_dir.resolve()
        if args.artifact_dir
        else Path(tempfile.mkdtemp(prefix="logloom-context-excerpt-"))
    )
    artifacts.mkdir(parents=True, exist_ok=True)
    print(f"Evidence directory {artifacts}", flush=True)

    with (artifacts / "smoke.log").open("w", encoding="utf-8") as log:
        def report(message: str) -> None:
            print(message, file=log, flush=True)
            print(message, flush=True)

        try:
            binary = resolve_binary(args.bin)
            with tempfile.TemporaryDirectory(prefix="logloom-excerpt-inputs-") as temporary:
                inputs = Path(temporary)
                original_bytes = {
                    source: ("\n".join(lines) + "\n").encode("utf-8")
                    for source, lines in FIXTURES.items()
                }
                for source, data in original_bytes.items():
                    (inputs / source).write_bytes(data)

                cli_output = run_cli(binary, inputs, artifacts)
                report("CLI excerpt passed with three matches and nine unique raw lines across two sources.")
                with serve_logs(binary, inputs) as base_url:
                    run_browser(base_url, artifacts, cli_output, inputs)
                report("Canceling browser confirmation sent zero export requests and produced zero downloads.")
                report("Browser all-sources download matched the CLI excerpt byte for byte.")
                report("Browser source-filtered download contained two matches and five raw lines from 订单服务.log.")
                report(f"Browser displayed the pre-download privacy notice: {PRIVACY_NOTICE}")
                report(f"Browser required this Simplified Chinese confirmation before each download: {SHARING_CONFIRMATION}")
                report("Browser reported zero console errors, uncaught page errors, or HTTP 4xx/5xx responses.")

                for source, data in original_bytes.items():
                    if (inputs / source).read_bytes() != data:
                        raise AssertionError(f"Export modified input log {source}")
                report("Both input logs were preserved byte for byte.")
        except Exception as error:
            report(f"Log context excerpt smoke test failed\n{error}")
            return 1

        report("Log context excerpt smoke test passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
