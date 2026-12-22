# 错误上下文导出示例

`service.jsonl` 是一份合成的服务日志，包含请求开始、连接池告警、匹配的数据库错误、重试记录和另一条不匹配的认证错误。它用于演示 `error-context` 和 `error-context-export` 如何保留原始来源、行号和上下文边界。

在仓库根目录构建后运行：

```sh
cargo build --locked
logloom error-context-export examples/error_context_export/service.jsonl \
  --query 'database connection pool exhausted' \
  --before 2 --after 1 \
  --output ./error-context.txt
cat ./error-context.txt
```

命令会命中第 4 行，并输出第 2 至第 5 行。第 4 行以 `>` 标记，其他上下文行以空格标记。`--output -` 或省略 `--output` 可将结果写到标准输出。
