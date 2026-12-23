# Context search 示例

`api.log` 和 `worker.log` 是合成、脱敏的多行日志。它们用 `CTX_MATCH` 演示查询命中行的前后文窗口、文件首尾边界、同一文件中的相邻命中，以及多个来源之间的文件边界。

从仓库根目录构建并运行查询：

```sh
cargo build --locked
./target/debug/logloom \
  examples/context_search/api.log examples/context_search/worker.log \
  --query CTX_MATCH --before-context 1 --after-context 1
```

第 1 行和第 8 行的窗口会在文件边界处截断。第 4、5 行是相邻命中，重叠的上下文只输出一次。`worker.log` 的第 2 行只会显示该文件的第 1、3 行作为上下文，不会跨到 `api.log`。

将查询词改为 `CTX_NO_MATCH` 会输出 `关键词查询结果（0 条）：`，且不会输出任何日志行。`scripts/smoke_context_search.sh` 会自动运行这些命中和无匹配场景并校验来源、行号、标记、顺序及去重结果。
