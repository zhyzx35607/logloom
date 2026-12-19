#!/usr/bin/env python3
"""通过真实本地工作台 API 验证字段筛选及 JSONL 导出。"""

import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import tempfile
import time
from pathlib import Path
from urllib.error import URLError
from urllib.parse import urlencode
from urllib.request import urlopen


def fetch(base_url: str, endpoint: str, query: dict[str, str], timeout: float = 10.0):
    url = f"{base_url}{endpoint}?{urlencode(query)}"
    try:
        with urlopen(url, timeout=timeout) as response:
            if response.status != 200:
                raise AssertionError(f"{endpoint} 返回 HTTP {response.status}")
            return response.headers, response.read()
    except URLError as error:
        raise RuntimeError(f"无法请求 {endpoint}：{error}") from error


def verify_search_page(base_url: str) -> None:
    _, page_body = fetch(base_url, "/", {})
    page = page_body.decode("utf-8")
    required_controls = (
        'id="field-filter" name="field"',
        'id="value-filter" name="value"',
        'id="results-list"',
        'id="export-jsonl-button"',
        'id="export-csv-button"',
    )
    missing_controls = [control for control in required_controls if control not in page]
    if missing_controls:
        raise AssertionError(f"网页缺少字段筛选或结果导出控件：{missing_controls!r}")


def stop_server(process: subprocess.Popen) -> None:
    if process.poll() is not None:
        return
    if os.name == "posix":
        os.killpg(process.pid, signal.SIGTERM)
    else:
        process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        if os.name == "posix":
            os.killpg(process.pid, signal.SIGKILL)
        else:
            process.kill()
        process.wait(timeout=3)


def server_command(binary: Path | None, log_path: Path, repo_root: Path) -> list[str]:
    if binary is not None:
        binary = binary.resolve()
        if not binary.is_file() or not os.access(binary, os.X_OK):
            raise SystemExit(f"logloom 可执行文件不存在或不可执行：{binary}")
        return [str(binary), str(log_path), "--no-open"]

    cargo = shutil.which("cargo")
    if cargo is None:
        raise SystemExit("未找到 cargo；请安装 Rust，或通过参数指定 logloom 可执行文件")
    return [
        cargo,
        "run",
        "--quiet",
        "--manifest-path",
        str(repo_root / "Cargo.toml"),
        "--bin",
        "logloom",
        "--",
        str(log_path),
        "--no-open",
    ]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="可选的 logloom 可执行文件路径")
    args = parser.parse_args()
    binary = args.binary
    if binary is None and os.environ.get("LOGLOOM_BINARY"):
        binary = Path(os.environ["LOGLOOM_BINARY"])
    repo_root = Path(__file__).resolve().parents[1]

    timestamp = "2026-12-18T10:00:00Z"
    matching_record = {
        "timestamp": timestamp,
        "level": "INFO",
        "service": "payments",
        "request_id": "field-filter-smoke-1",
        "message": '字段筛选命中，保留逗号, 引号 "及完整原始行',
    }
    records = [
        matching_record,
        {
            "timestamp": timestamp,
            "level": "INFO",
            "service": "identity",
            "message": "错误值干扰项，message 中出现 service=payments",
        },
        {
            "timestamp": timestamp,
            "level": "INFO",
            "component": "payments",
            "message": "错误字段干扰项，只有 component=payments",
        },
    ]
    raw_lines = [json.dumps(record, ensure_ascii=False, separators=(",", ":")) for record in records]

    with tempfile.TemporaryDirectory(prefix="logloom-field-filter-") as temporary_dir:
        temporary_path = Path(temporary_dir)
        log_path = temporary_path / "field-filter.jsonl"
        log_path.write_text("\n".join(raw_lines) + "\n", encoding="utf-8")

        environment = os.environ.copy()
        environment["LOGLOOM_BOOKMARKS"] = str(temporary_path / "bookmarks.json")
        environment["LOGLOOM_SAVED_SEARCHES"] = str(temporary_path / "saved-searches.json")
        server_log = temporary_path / "server.log"
        with server_log.open("w", encoding="utf-8") as output:
            process = subprocess.Popen(
                server_command(binary, log_path, repo_root),
                cwd=repo_root,
                env=environment,
                stdout=output,
                stderr=subprocess.STDOUT,
                text=True,
                start_new_session=os.name == "posix",
            )

        try:
            deadline = time.monotonic() + 60
            url_pattern = re.compile(r"http://127\.0\.0\.1:\d+/?")
            base_url = None
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    break
                startup_output = server_log.read_text(encoding="utf-8", errors="replace")
                match = url_pattern.search(startup_output)
                if match:
                    base_url = match.group(0).rstrip("/")
                    break
                time.sleep(0.1)
            if base_url is None:
                startup_output = server_log.read_text(encoding="utf-8", errors="replace")
                raise RuntimeError(f"本地工作台未能启动：\n{startup_output}")

            verify_search_page(base_url)
            filters = {"field": "service", "value": "payments"}
            _, search_body = fetch(base_url, "/api/search", filters)
            search_result = json.loads(search_body.decode("utf-8"))
            search_rows = search_result["results"]
            if search_result["total"] != 1 or len(search_rows) != 1:
                raise AssertionError(f"字段筛选结果应为 1 条，实际为 {search_result!r}")

            search_row = search_rows[0]
            expected_fields = matching_record.copy()
            expected_values = {
                "id": 0,
                "source": str(log_path),
                "line_number": 1,
                "timestamp": timestamp,
                "level": "INFO",
                "message": matching_record["message"],
                "raw": raw_lines[0],
            }
            for field, expected in expected_values.items():
                if search_row.get(field) != expected:
                    raise AssertionError(
                        f"/api/search 的 {field} 不正确："
                        f"实际={search_row.get(field)!r}，预期={expected!r}"
                    )
            if search_row.get("fields") != expected_fields:
                raise AssertionError(
                    f"/api/search 的解析字段不正确：{search_row.get('fields')!r}"
                )

            headers, export_body = fetch(
                base_url, "/api/export", {**filters, "format": "jsonl"}
            )
            disposition = headers.get("Content-Disposition", "")
            if "filename=logloom-results.jsonl" not in disposition:
                raise AssertionError(f"JSONL 下载文件名不正确：{disposition!r}")
            if headers.get_content_type() != "application/x-ndjson":
                raise AssertionError(
                    f"JSONL 响应类型不正确：{headers.get_content_type()!r}"
                )

            export_rows = [
                json.loads(line)
                for line in export_body.decode("utf-8").splitlines()
                if line.strip()
            ]
            if len(export_rows) != 1:
                raise AssertionError(f"JSONL 应仅包含 1 条匹配记录，实际为 {len(export_rows)} 条")
            export_row = export_rows[0]
            if export_row.get("raw") != raw_lines[0]:
                raise AssertionError("JSONL 未完整保留匹配记录的原始行")
            if [row.get("raw") for row in export_rows] != [search_row["raw"]]:
                raise AssertionError("JSONL 导出记录与 /api/search 筛选结果不一致")
            for field in ("id", "source", "line_number", "timestamp", "level", "message", "fields"):
                if export_row.get(field) != search_row.get(field):
                    raise AssertionError(f"JSONL 的 {field} 与 /api/search 结果不一致")

            print("字段筛选实跑验证通过：网页控件齐全，API 命中 1 条，JSONL 仅含匹配完整原始行。")
        finally:
            stop_server(process)


if __name__ == "__main__":
    main()
