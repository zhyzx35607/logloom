# Trace 时间线示例

本目录包含三份合成、脱敏的日志，用同一个 `trace_id` 演示跨文件请求追踪。日志中的编号、消息和路径均为示例值，不对应真实系统或客户数据。

从仓库根目录构建并运行文本输出：

```sh
cargo build --locked
./target/debug/logloom trace \
  --request-id trace-demo-42 \
  --field trace_id \
  examples/trace_timeline/gateway.jsonl \
  examples/trace_timeline/worker.log \
  examples/trace_timeline/payments.jsonl
```

也可以用 `--json` 检查机器可读结果：

```sh
./target/debug/logloom trace \
  --request-id trace-demo-42 \
  --field trace_id \
  --json \
  examples/trace_timeline/gateway.jsonl \
  examples/trace_timeline/worker.log \
  examples/trace_timeline/payments.jsonl \
  > /tmp/trace-demo-42.json
```

预期结果：

- 精确匹配 7 条记录，其中 6 条有时间戳，1 条没有可识别时间。
- 有时间的记录按 UTC 时间升序排列，时间范围为 `2026-12-22T09:00:03Z` 至 `2026-12-22T09:00:10Z`，跨度为 7 秒。
- 没有时间戳的支付重试记录单独出现在 `undated_events`，不会影响时间范围计算。
- `trace-demo-420` 是相似但不同的编号，不应出现在匹配结果中。
- JSON 结果保留每条记录的 `source`、`line_number` 和 `raw`，便于回到原始日志位置。

三份输入分别演示网关 JSONL、worker 普通文本日志，以及支付成功、失败和无时间戳记录。命令只读取这些输入文件；JSON 输出通过重定向写入单独的临时文件。
