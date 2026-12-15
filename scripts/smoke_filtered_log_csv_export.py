#!/usr/bin/env python3
"""通过真实本地工作台 API 核对筛选结果 CSV 导出。"""

import argparse
import csv
import io
import json
import os
import re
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


def stop_server(process: subprocess.Popen) -> None:
    if process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=3)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", type=Path, help="logloom 可执行文件路径")
    args = parser.parse_args()
    target_directory = Path(os.environ.get("CARGO_TARGET_DIR", "target"))
    binary = args.binary or Path(
        os.environ.get("LOGLOOM_BINARY", str(target_directory / "release" / "logloom"))
    )
    binary = binary.resolve()
    if not binary.is_file() or not os.access(binary, os.X_OK):
        raise SystemExit(f"logloom 可执行文件不存在或不可执行：{binary}")

    timestamp = "2026-12-14T10:00:05Z"
    message = 'CSV 导出校验失败, 收到 "意外响应"\n需要复查'
    with tempfile.TemporaryDirectory(prefix="logloom-csv-export-") as temporary_dir:
        temporary_path = Path(temporary_dir)
        log_path = temporary_path / "api,primary.jsonl"
        records = [
            {"timestamp": timestamp, "level": "ERROR", "message": message},
            {"timestamp": timestamp, "level": "INFO", "message": "CSV 导出校验正常记录"},
            {
                "timestamp": "2026-12-14T10:00:11Z",
                "level": "ERROR",
                "message": "CSV 导出校验超出时间范围",
            },
        ]
        raw_lines = [json.dumps(record, ensure_ascii=False) for record in records]
        log_path.write_text("\n".join(raw_lines) + "\n", encoding="utf-8")

        environment = os.environ.copy()
        environment["LOGLOOM_BOOKMARKS"] = str(temporary_path / "bookmarks.json")
        environment["LOGLOOM_SAVED_SEARCHES"] = str(temporary_path / "saved-searches.json")
        server_log = temporary_path / "server.log"
        with server_log.open("w", encoding="utf-8") as output:
            process = subprocess.Popen(
                [str(binary), str(log_path), "--no-open"],
                cwd=temporary_path,
                env=environment,
                stdout=output,
                stderr=subprocess.STDOUT,
                text=True,
            )

        try:
            deadline = time.monotonic() + 15
            url_pattern = re.compile(r"http://127\.0\.0\.1:\d+/")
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

            filters = {
                "q": "CSV 导出校验",
                "level": "ERROR",
                "from": "2026-12-14T10:00:00Z",
                "to": "2026-12-14T10:00:10Z",
            }
            _, search_body = fetch(base_url, "/api/search", filters)
            search_result = json.loads(search_body.decode("utf-8"))
            search_rows = search_result["results"]
            if search_result["total"] != 1 or len(search_rows) != 1:
                raise AssertionError(f"筛选结果应为 1 条，实际为 {search_result!r}")

            headers, csv_body = fetch(base_url, "/api/export", {**filters, "format": "csv"})
            disposition = headers.get("Content-Disposition", "")
            if 'filename=logloom-results.csv' not in disposition:
                raise AssertionError(f"CSV 下载文件名不正确：{disposition!r}")
            if not headers.get_content_type() == "text/csv":
                raise AssertionError(f"CSV 响应类型不正确：{headers.get_content_type()!r}")

            csv_text = csv_body.decode("utf-8")
            csv_reader = csv.DictReader(io.StringIO(csv_text))
            csv_rows = list(csv_reader)
            expected_header = [
                "id", "source", "line_number", "timestamp", "level", "message", "raw", "fields"
            ]
            if list(csv_reader.fieldnames or []) != expected_header:
                raise AssertionError("CSV 标题列不正确")
            if len(csv_rows) != 1:
                raise AssertionError(f"CSV 应包含 1 条筛选结果，实际为 {len(csv_rows)} 条")

            search_row = search_rows[0]
            csv_row = csv_rows[0]
            expected_values = {
                "id": str(search_row["id"]),
                "source": str(log_path),
                "line_number": "1",
                "timestamp": timestamp,
                "level": "ERROR",
                "message": message,
                "raw": raw_lines[0],
            }
            for field, expected in expected_values.items():
                search_value = str(search_row.get(field))
                if search_value != expected or csv_row.get(field) != expected:
                    raise AssertionError(
                        f"{field} 与筛选结果不一致：search={search_value!r}, "
                        f"csv={csv_row.get(field)!r}, expected={expected!r}"
                    )
            if json.loads(csv_row["fields"]) != search_row["fields"]:
                raise AssertionError("CSV fields 与查询结果不一致")
            if csv_row["raw"] != raw_lines[0]:
                raise AssertionError("CSV 未保留原始日志内容")
            if "超出时间范围" in csv_text or "正常记录" in csv_text:
                raise AssertionError("CSV 包含不符合当前筛选条件的日志")

            print("筛选日志 CSV 导出实跑验证通过：筛选结果 1 条，CSV 字段、来源、行号与原文一致。")
        finally:
            stop_server(process)


if __name__ == "__main__":
    main()
