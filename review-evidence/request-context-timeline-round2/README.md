# 错误日志请求上下文时间线 Round 2 证据

本目录中的日志输入均为本地合成数据。浏览器由正式发布版 `logloom` 服务提供，Playwright 使用真实 Chromium 操作页面；不是 mock 截图或手工制作的下载文件。

## 证据索引

- `screenshots/error-search-result.png`：错误日志搜索结果和展开上下文入口。
- `screenshots/expanded-error-action.png`：目标错误卡片的展开操作。
- `screenshots/request-context-timeline.png`：同一请求的时间线及错误前后日志。页面显示 `request_id=smokeReqContext2026122117`、7 条命中和跨来源记录。
- `screenshots/error-without-request-id.png`：没有 `request_id` / `trace_id` 的错误日志及不可展开原因提示。
- `请求上下文-smokeReqContext2026122117.md`：浏览器实际下载并以 UTF-8 读取的 Markdown 文件，含关联字段和值、原始日志、来源文件和原始行号。
- `api.jsonl`、`worker.jsonl`：实际加载的两份合成日志；`unloaded.jsonl` 含同一请求标识但未加载，时间线和下载均不包含它。
- `smoke.log`：真实浏览器冒烟执行记录，包括精确匹配、跨文件与行号、时间排序、未加载文件/近似 ID 排除、无标识提示、下载和浏览器错误检查。
- `workflow.log`：按 `.github/workflows/ci.yml` 原顺序逐条运行的本地 CI 命令及输出。
- `feature.patch`：独立于证据材料的完整实现补丁；可直接审阅，或在仓库基线使用 `git apply --unidiff-zero` 应用。
- `build.log`、`server.log`：该浏览器证据使用的构建与本地服务输出。

## 复核要点

- 仅匹配当前已加载文件中 JSON `request_id` / `trace_id` 字段与值均完全相同的记录；近似编号、正文中的编号、无标识错误和未加载文件都不会混入。
- 有效时间按时间排序，同时间按来源和原始行号稳定排序；没有可解析时间戳的记录单独置后并标为“无时间戳”。
- 下载正文保留每条匹配日志原文、来源及其在原文件中的行号，并可直接用 UTF-8 查看。
- 冒烟数据为合成内容；截图与下载均保留在本目录，可直接打开复核。
