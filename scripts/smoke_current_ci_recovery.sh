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
        printf '未找到 Logloom 可执行文件。请先构建程序，或通过 LOGLOOM_BIN 指定路径。\n' >&2
        exit 1
    fi
fi

if [[ $logloom_bin != /* ]]; then
    logloom_bin="$repo_root/$logloom_bin"
fi
if [[ ! -x $logloom_bin ]]; then
    printf 'Logloom 可执行文件不存在或不可执行。\n' >&2
    exit 1
fi

tmp_parent=${TMPDIR:-/tmp}
fixture_dir=$(mktemp -d "${tmp_parent%/}/logloom-current-ci-recovery.XXXXXX")
trap 'rm -rf -- "$fixture_dir"' EXIT

cat >"$fixture_dir/service.log" <<'EOF'
2026-12-16T10:00:01Z INFO api service started
2026-12-16T10:00:02Z ERROR CURRENT_CI_RECOVERY_API_7D9B database connection pool exhausted
2026-12-16T10:00:03Z INFO api retry scheduled
EOF

cat >"$fixture_dir/worker.log" <<'EOF'
2026-12-16T10:00:01Z INFO worker started
2026-12-16T10:00:02Z WARN CURRENT_CI_RECOVERY_WORKER_A4E2 retrying sanitized job
2026-12-16T10:00:03Z INFO worker healthy
EOF

python3 - "$logloom_bin" "$fixture_dir" "$repo_root/tests/acceptance/current-ci-recovery.png" "${CURRENT_CI_RECOVERY_TIMEOUT:-25}" <<'PY'
import os
import queue
import re
import shlex
import subprocess
import sys
import threading
import time
from pathlib import Path
from urllib.parse import urlsplit, urlunsplit


API_MARKER = "CURRENT_CI_RECOVERY_API_7D9B"
WORKER_MARKER = "CURRENT_CI_RECOVERY_WORKER_A4E2"
SERVICE_LINES = [
    "2026-12-16T10:00:01Z INFO api service started",
    "2026-12-16T10:00:02Z ERROR CURRENT_CI_RECOVERY_API_7D9B database connection pool exhausted",
    "2026-12-16T10:00:03Z INFO api retry scheduled",
]
WORKER_LINES = [
    "2026-12-16T10:00:01Z INFO worker started",
    "2026-12-16T10:00:02Z WARN CURRENT_CI_RECOVERY_WORKER_A4E2 retrying sanitized job",
    "2026-12-16T10:00:03Z INFO worker healthy",
]


def stop_server(process):
    if process is None or process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=4)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=4)


def start_server(binary, directory, timeout):
    environment = os.environ.copy()
    environment["LOGLOOM_BOOKMARKS"] = str(directory / "bookmarks.json")
    environment["LOGLOOM_SAVED_SEARCHES"] = str(directory / "saved-searches.json")
    process = subprocess.Popen(
        [str(binary), "--follow", "service.log", "worker.log", "--no-open"],
        cwd=directory,
        env=environment,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        bufsize=1,
    )
    output = queue.Queue()

    def collect_output():
        for line in process.stdout:
            output.put(line.rstrip())

    threading.Thread(target=collect_output, daemon=True).start()
    startup_lines = []
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            line = output.get(timeout=0.1)
            startup_lines.append(line)
            match = re.search(r"https?://127\.0\.0\.1:\d+(?:/[^\s]*)?", line)
            if match:
                parsed = urlsplit(match.group(0))
                base_url = urlunsplit((parsed.scheme, parsed.netloc, parsed.path, parsed.query, ""))
                return process, base_url
        except queue.Empty:
            if process.poll() is not None:
                break
    stop_server(process)
    raise RuntimeError("Logloom 工作台未能启动：\n" + "\n".join(startup_lines))


def run_browser_checks(base_url, screenshot_path, timeout):
    try:
        from playwright.sync_api import expect, sync_playwright
    except ImportError as error:
        raise RuntimeError("需要预装 Python Playwright 和 Chromium；此脚本不会下载浏览器。") from error

    console_errors = []
    page_errors = []
    server_errors = []
    timeout_ms = int(timeout * 1000)

    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True, args=["--no-sandbox"])
        try:
            print(f"浏览器：Chromium {browser.version}")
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
            page.goto(base_url, wait_until="networkidle", timeout=timeout_ms)
            expect(page.locator("#tail-button")).to_have_attribute("aria-pressed", "true")

            source_filter = page.locator("#source-filter")
            source_filter.select_option(label="service.log")
            query = page.locator("#query-input")
            cards = page.locator("#results-list .log-card")
            query.fill(API_MARKER)
            expect(cards).to_have_count(1)
            api_card = cards.first
            expect(api_card.locator(".log-message")).to_contain_text(API_MARKER)
            expect(api_card.locator(".log-source")).to_have_text("service.log")
            expect(api_card.locator(".log-line")).to_have_text("#2")
            print("网页关键词筛选：API 标记命中 1 条，来源 service.log 第 2 行。")

            api_card.locator(".expand-hint").click()
            expect(api_card.locator(".log-row")).to_have_attribute("aria-expanded", "true")
            expect(api_card.locator(".result-context-heading")).to_be_visible()
            expect(api_card.locator(".result-context-heading")).to_contain_text("service.log")
            expect(api_card.locator(".result-context-heading")).to_contain_text("匹配行：第 2 行")
            expect(api_card.locator(".result-context-number")).to_have_text(["第 1 行", "第 2 行", "第 3 行"])
            expect(api_card.locator(".result-context-raw")).to_have_text(SERVICE_LINES)
            expect(api_card.locator(".result-context-line.is-match")).to_have_count(1)
            expect(api_card.locator(".result-context-line.is-match .result-context-raw")).to_have_text(
                SERVICE_LINES[1]
            )
            print("网页上下文展开：service.log 第 1–3 行可见，命中行标记正确。")

            api_card.locator(".expand-hint").click()
            expect(api_card.locator(".log-row")).to_have_attribute("aria-expanded", "false")
            expect(api_card.locator(".result-context-heading")).to_have_count(0)
            expect(query).to_have_value(API_MARKER)
            expect(cards).to_have_count(1)
            print("网页上下文收起：上下文面板关闭，筛选结果保留。")

            source_filter.select_option(label="worker.log")
            expect(cards).to_have_count(0)
            query.fill(WORKER_MARKER)
            expect(cards).to_have_count(1)
            worker_card = cards.first
            expect(worker_card.locator(".log-message")).to_contain_text(WORKER_MARKER)
            expect(worker_card.locator(".log-source")).to_have_text("worker.log")
            expect(worker_card.locator(".log-line")).to_have_text("#2")
            print("网页切换文件：选择 worker.log 后筛选 WORKER 标记，命中第 2 行。")
            worker_card.locator(".expand-hint").click()
            expect(worker_card.locator(".result-context-heading")).to_be_visible()
            expect(worker_card.locator(".result-context-heading")).to_contain_text("worker.log")
            expect(worker_card.locator(".result-context-raw")).to_have_text(WORKER_LINES)
            expect(worker_card.locator(".result-context-line.is-match")).to_have_count(1)
            print("网页上下文展开：worker.log 第 1–3 行可见，命中行标记正确。")

            if console_errors or page_errors or server_errors:
                raise AssertionError(
                    "browser errors detected: "
                    f"console={console_errors}, page={page_errors}, HTTP 5xx={server_errors}"
                )
            screenshot_path.parent.mkdir(parents=True, exist_ok=True)
            page.screenshot(path=screenshot_path, full_page=True)
        finally:
            browser.close()


def run_cli_checks(binary, fixture_dir):
    store_path = fixture_dir / "saved-searches.json"
    commands = [
        (
            "保存关键词搜索",
            [
                "saved-searches",
                "save",
                "当前 CI 恢复关键词",
                "--query",
                API_MARKER,
                "--source",
                "service.log",
                "--store",
                str(store_path),
            ],
            ("已保存搜索", API_MARKER),
        ),
        (
            "重跑关键词搜索",
            [
                "saved-searches",
                "run",
                "当前 CI 恢复关键词",
                "--store",
                str(store_path),
            ],
            (API_MARKER, "service.log:2:"),
        ),
        (
            "展开命中行上下文",
            [
                "context",
                "--file",
                "service.log",
                "--line",
                "2",
                "--before",
                "1",
                "--after",
                "1",
            ],
            tuple(SERVICE_LINES),
        ),
    ]
    for label, arguments, expected in commands:
        command = [str(binary), *arguments]
        print(f"真实 CLI：{label}")
        print("$ " + shlex.join(command))
        result = subprocess.run(
            command,
            cwd=fixture_dir,
            check=False,
            capture_output=True,
            text=True,
        )
        if result.stdout:
            print(result.stdout.rstrip())
        if result.stderr:
            print(result.stderr.rstrip(), file=sys.stderr)
        if result.returncode != 0:
            raise AssertionError(f"CLI 退出码为 {result.returncode}：{label}")
        if any(value not in result.stdout for value in expected):
            raise AssertionError(f"CLI 输出缺少预期内容：{label}")


def main():
    binary = Path(sys.argv[1]).resolve()
    fixture_dir = Path(sys.argv[2]).resolve()
    screenshot_path = Path(sys.argv[3]).resolve()
    timeout = float(sys.argv[4])
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise FileNotFoundError("Logloom 可执行文件不存在或不可执行。")
    process = None
    try:
        process, base_url = start_server(binary, fixture_dir, timeout)
        print("临时脱敏日志：service.log、worker.log")
        run_cli_checks(binary, fixture_dir)
        run_browser_checks(base_url, screenshot_path, timeout)
    finally:
        stop_server(process)
    print("当前 CI 故障恢复浏览器冒烟验证通过。")
    print("截图：tests/acceptance/current-ci-recovery.png")


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"当前 CI 故障恢复浏览器冒烟验证失败：{error}", file=sys.stderr)
        raise SystemExit(1)
PY
