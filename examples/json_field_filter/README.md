# JSON 字段筛选示例

`events.jsonl` 包含两条 `payments` 记录、一条其他服务记录，以及一条格式错误的 JSON 行。运行下面的命令可导出两条匹配记录；输出文件只包含原始 JSON 行：

```sh
logloom json-filter examples/json_field_filter/events.jsonl \
  --field context.service --value payments \
  --output ./payments.jsonl
```

将值改为 `missing-service` 会得到无匹配提示，并创建空的 `payments.jsonl`。格式错误行会在终端报告来源和行号，不会写入导出文件。`matched-payments.jsonl` 是两条匹配记录的预期内容。
