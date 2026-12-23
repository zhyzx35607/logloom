# 错误高峰示例

`api.jsonl` 和 `worker.jsonl` 是脱敏的合成日志，包含普通 `INFO` / `WARN` 记录、跨文件错误、两个并列的 1 分钟高峰，以及两条无效时间戳错误。样例不包含真实主机名、用户数据或凭据。

从仓库根目录运行正式 CLI：

```sh
cargo run --locked -- peaks --granularity 1m \
  examples/error_peaks/api.jsonl examples/error_peaks/worker.jsonl
```

命令默认使用 1 分钟窗口；可用 `--granularity` 或 `--window` 指定 `1m`、`5m`。`--from` 和 `--to` 可分别或同时限定时间范围，包含所给边界；时间可写为 `YYYY-MM-DD`、ISO 8601 或 Unix 时间戳，省略时区时按 UTC 解释。窗口按 UTC 固定边界对齐，只统计 `ERROR`、`FATAL` 和 `CRITICAL`。未指定时间范围时，结果共计 6 条错误，其中 4 条带有效时间戳、2 条时间戳无效；无效时间戳错误计入总数但不进入时间桶。时间范围只筛选带有效时间戳的错误；缺少或无效时间戳的错误仍计入总数并单独计数。

`10:00` 和 `10:02` UTC 两个分钟桶各有 2 条错误，并列桶按时间先后排列。每桶显示代表来源、原始日志及可复制的上下文命令；代表来源分别是 `api.jsonl:2` 和 `api.jsonl:5`。普通日志不计入错误总数。

也可使用高峰结果中打印的上下文命令，或按来源和行号查看同一文件内的前后文：

```sh
cargo run --locked -- context \
  --file examples/error_peaks/api.jsonl --line 5 --before 1 --after 1
```

该命令显示 `api.jsonl` 第 4 至第 6 行，并用 `>` 标记第 5 行错误。上下文命令一次读取一个来源文件；若要检查另一文件，可将 `--file` 改为 `examples/error_peaks/worker.jsonl`，并将 `--line` 改为 `4`。
