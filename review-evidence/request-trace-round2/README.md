# 跨文件请求追踪 Round 2 审查证据

- 基线提交：`7686b618b93463918cc311ac08fe5bf053210331`
- 功能提交：`1f0df1f79fe0f2ad9186be6337cfa047a31dac61`
完整相对补丁：[`feature.patch`](feature.patch)

## 补丁范围

`feature.patch` 是上述父提交到功能提交的完整二进制安全 Git 补丁，不是节选。它包含 `.github/workflows/ci.yml`、`README.md` 和 `scripts/smoke_request_trace.py` 的全部变更。工作流只在 `cargo build --release` 后增加正式产物冒烟步骤；其余既有步骤均仍在原顺序中。

## 既有断言保留

冒烟脚本重命名了旧 `request-trail` 检查函数，但保留了旧检查语义：JSON 请求编号、四条有时间事件及精确时间顺序、无时间事件为空、来源与行号、相似编号排除、原始日志非空，以及缺失编号和“没有找到匹配日志”提示。新 `trace` 检查另外精确核对跨文件事件、同时间稳定顺序、无时间事件和跨度；未以新断言取代旧断言。

## 正式产物实跑

[`trace-release.log`](trace-release.log) 保存了 `target/release/logloom` 的完整帮助、帮助中的双文件 `trace_id` 示例实跑、命中 JSON、空结果、直接调用正式产物的冒烟脚本输出，以及输入文件查询前、匹配后和空查询后的 SHA-256。日志数据为本地合成内容；临时绝对路径已统一脱敏为 `<TMP>`，不影响命令参数或程序输出语义。

输出可核对：时间从 `10:00:01Z` 到 `10:00:03Z` 排序；同为 `10:00:03Z` 的记录稳定按显式输入文件顺序排列；每个命中均有文件和原始行号；`trace-170` 及正文仅提到编号的记录未命中；无时间记录独立进入 `undated_events`；缺失编号显示 0 条精确匹配；所有查询前后两份输入的 SHA-256 保持一致。

## 最终 CI 记录

提交本证据后，按 `.github/workflows/ci.yml` 的 YAML 顺序逐条本地运行所有 `run:` 命令；先清除本机继承的 `CARGO_TARGET_DIR`，以保持工作流的仓库内默认 `target/` 产物路径。最终运行记录包括运行时完整 `HEAD_SHA`、所有命令和完整输出，保存在 `/tmp/logloom-ci-<HEAD_SHA>.log`；交付时报告该文件的确切路径、提交 SHA 与最终 `ALL CI COMMANDS PASSED` 状态。不得把父提交上的成功记录误记为最终提交的结果。

提交前对本轮变更文件（包括本目录证据）执行密钥与脱敏检查；最终结果在交付说明中报告。最终完整 `HEAD_SHA` 的所有工作流命令输出保存在仓库外的 `/tmp/logloom-ci-<HEAD_SHA>.log`，避免把尚未运行的记录纳入提交。
