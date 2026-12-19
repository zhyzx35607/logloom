#!/usr/bin/env python3
"""通过真实本地工作台 API 核对时间筛选和 CSV/JSONL 导出。"""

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


CSV_HEADER = ["id", "source", "line_number", "timestamp", "level", "message", "raw", "fields"]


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

    start = "2026-12-14T10:00:00Z"
    end = "2026-12-14T10:00:10Z"
    message = 'CSV 范围, 收到 "意外响应"\n需要复查'
    records = [
        {"timestamp": start, "level": "ERROR", "message": message, "request_id": "from"},
        {"timestamp": "2026-12-14T10:00:05Z", "level": "ERROR", "message": "CSV 范围中间记录"},
        {"timestamp": end, "level": "ERROR", "message": "CSV 范围终点"},
        {"timestamp": "2026-12-14T09:59:59Z", "level": "ERROR", "message": "CSV 范围外之前"},
        {"timestamp": "2026-12-14T10:00:11Z", "level": "ERROR", "message": "CSV 范围外之后"},
        {"level": "ERROR", "message": "CSV 范围无时间戳"},
    ]

    with tempfile.TemporaryDirectory(prefix="logloom-csv-export-") as temporary_dir:
        temporary_path = Path(temporary_dir)
        log_path = temporary_path / "api,primary.jsonl"
        raw_lines = [json.dumps(record, ensure_ascii=False) for record in records]
        log_path.write_text("\n".join(raw_lines) + "\n", encoding="utf-8")
        environment = os.environ.copy()
        environment["LOGLOOM_BOOKMARKS"] = str(temporary_path / "bookmarks.json")
        environment["LOGLOOM_SAVED_SEARCHES"] = str(temporary_path / "saved-searches.json")
        server_log = temporary_path / "server.log"
        with server_log.open("w", encoding="utf-8") as output:
            process = subprocess.Popen(
                [str(binary), str(log_path), "--no-open"], cwd=temporary_path,
                env=environment, stdout=output, stderr=subprocess.STDOUT, text=True,
            )

        try:
            deadline = time.monotonic() + 15
            url_pattern = re.compile(r"http://127\.0\.0\.1:\d+/")
            base_url = None
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    break
                match = url_pattern.search(server_log.read_text(encoding="utf-8", errors="replace"))
                if match:
                    base_url = match.group(0).rstrip("/")
                    break
                time.sleep(0.1)
            if base_url is None:
                startup_output = server_log.read_text(encoding="utf-8", errors="replace")
                raise RuntimeError(f"本地工作台未能启动：\n{startup_output}")

            filters = {"q": "CSV 范围", "level": "ERROR", "from": start, "to": end}
            _, search_body = fetch(base_url, "/api/search", filters)
            search_result = json.loads(search_body.decode("utf-8"))
            search_rows = search_result["results"]
            if search_result["total"] != 3 or len(search_rows) != 3:
                raise AssertionError(f"起止边界内应为 3 条：{search_result!r}")
            if [row["id"] for row in search_rows] != [0, 1, 2]:
                raise AssertionError("搜索结果未保留边界内的源日志顺序")
            if [row["timestamp"] for row in search_rows] != [start, "2026-12-14T10:00:05Z", end]:
                raise AssertionError("起止边界未包含，或范围外日志未排除")

            _, limited_body = fetch(base_url, "/api/search", {**filters, "limit": "1"})
            limited_result = json.loads(limited_body.decode("utf-8"))
            if limited_result["total"] != 3 or len(limited_result["results"]) != 1:
                raise AssertionError(f"limit=1 分页结果不正确：{limited_result!r}")

            _, jsonl_body = fetch(
                base_url, "/api/export", {**filters, "format": "jsonl", "limit": "1"}
            )
            jsonl_rows = [json.loads(line) for line in jsonl_body.decode("utf-8").splitlines() if line]
            if jsonl_rows != search_rows:
                raise AssertionError("JSONL 导出未包含与 search total 对应的完整结果")

            headers, csv_body = fetch(
                base_url, "/api/export", {**filters, "format": "csv", "limit": "1"}
            )
            if 'filename=logloom-results.csv' not in headers.get("Content-Disposition", ""):
                raise AssertionError("CSV 下载文件名不正确")
            if headers.get_content_type() != "text/csv":
                raise AssertionError(f"CSV 响应类型不正确：{headers.get_content_type()!r}")
            csv_text = csv_body.decode("utf-8")
            reader = csv.DictReader(io.StringIO(csv_text))
            csv_rows = list(reader)
            if list(reader.fieldnames or []) != CSV_HEADER or len(csv_rows) != search_result["total"]:
                raise AssertionError("CSV 标题或导出总数与 search total 不一致")
            if [int(row["id"]) for row in csv_rows] != [row["id"] for row in search_rows]:
                raise AssertionError("CSV 导出结果与 search 结果不一致")
            for search_row, csv_row in zip(search_rows, csv_rows):
                for field in ("source", "line_number", "timestamp", "level", "message", "raw"):
                    if csv_row[field] != str(search_row.get(field) or ""):
                        raise AssertionError(f"CSV {field} 与 search 结果不一致")
                if json.loads(csv_row["fields"]) != search_row["fields"]:
                    raise AssertionError("CSV fields 与 search 结果不一致")
            if f'"{log_path}"' not in csv_text or '""意外响应""' not in csv_text:
                raise AssertionError("CSV 未正确转义逗号或双引号")
            if message not in [row["message"] for row in csv_rows]:
                raise AssertionError("CSV 未保留消息中的换行字段")
            if any(token in csv_text for token in ("范围外", "无时间戳")):
                raise AssertionError("CSV 包含范围外或无时间戳日志")

            empty_filters = {**filters, "q": "不存在的 CSV 记录"}
            _, empty_search_body = fetch(base_url, "/api/search", empty_filters)
            empty_search = json.loads(empty_search_body.decode("utf-8"))
            if empty_search["total"] != 0 or empty_search["results"]:
                raise AssertionError(f"无匹配搜索应返回 total=0：{empty_search!r}")
            _, empty_jsonl = fetch(
                base_url, "/api/export", {**empty_filters, "format": "jsonl"}
            )
            if empty_jsonl != b"":
                raise AssertionError("无匹配 JSONL 导出应为空")
            _, empty_csv = fetch(base_url, "/api/export", {**empty_filters, "format": "csv"})
            empty_reader = csv.reader(io.StringIO(empty_csv.decode("utf-8")))
            empty_rows = list(empty_reader)
            if empty_rows != [CSV_HEADER]:
                raise AssertionError("无匹配 CSV 导出应仅包含标题行")

            print("筛选日志 CSV/JSONL 导出实跑验证通过：时间边界、完整导出、空结果均一致。")
        finally:
            stop_server(process)


if __name__ == "__main__":
    main()
