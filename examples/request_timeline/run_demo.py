import os
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
BINARY_NAME = "logloom.exe" if os.name == "nt" else "logloom"
TARGET_DIR = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
BINARY = TARGET_DIR / "release" / BINARY_NAME
LOG_FILES = [
    ROOT / "examples" / "request_timeline" / "gateway.jsonl",
    ROOT / "examples" / "request_timeline" / "orders.log",
    ROOT / "examples" / "request_timeline" / "payments.jsonl",
]


def main():
    if not BINARY.is_file():
        print(
            f"未找到 release 二进制：{BINARY}\n"
            "请先在仓库根目录运行：cargo build --release",
            file=sys.stderr,
        )
        return 1

    missing_logs = [path for path in LOG_FILES if not path.is_file()]
    if missing_logs:
        print(
            "找不到示例日志：" + ", ".join(str(path) for path in missing_logs),
            file=sys.stderr,
        )
        return 1

    print("正在启动 Logloom 并载入三份请求时间线示例日志。", flush=True)
    try:
        return subprocess.call(
            [str(BINARY), *(str(path) for path in LOG_FILES)],
            cwd=ROOT,
        )
    except KeyboardInterrupt:
        return 130


if __name__ == "__main__":
    raise SystemExit(main())
