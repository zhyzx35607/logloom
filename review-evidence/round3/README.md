# Round 3 审查证据

本目录提供可直接审阅的完整功能差异、CI 输出、CLI/网页专项冒烟结果和脱敏截图。所有冒烟输入均为合成日志；仓库路径和临时路径已替换为 `<WORKSPACE>`、`<TMP>`，摘录默认仅保留日志文件名，不包含机器绝对路径。

## 证据索引

- `feature.diff`：`git diff --no-ext-diff --unified=3 b2b62a3..54f4da2` 的完整正文，不是零上下文摘要。正文包含既有冒烟脚本 `scripts/smoke_log_context.py`、`tests/e2e.sh` 的修改，以及 `src/diagnostic_exports/mod.rs` 导出实现、`src/cli.rs` 命令行入口、`src/main.rs` Web API、`web/app.js` 下载交互、`web/index.html` 导出窗口和专项冒烟脚本。
- `workflow.log`：严格按 `.github/workflows/ci.yml` 顺序执行的全部 24 条本地命令，逐条保留完整输出、`[exit 0]` 和末尾 `ALL CI COMMANDS PASSED`。
- `smoke-console.log`：发布版 ELF 信息、SHA-256，以及 `scripts/smoke_log_context_excerpt.py` 的完整冒烟输出。
- `smoke/smoke.log`、`smoke/cli.log`：专项冒烟汇总和 CLI 提示输出。
- `smoke/cli-excerpt.md`、`smoke/browser-all-sources.md`、`smoke/browser-filtered-source.md`：可逐行核对的 CLI/网页摘录正文；全量网页下载与 CLI 字节一致，按来源筛选时只保留 `订单服务.log`。
- `smoke/browser.png`：首次下载前的脱敏浏览器截图，显示前后文设置和“摘录保留原文，未自动脱敏，分享前请检查敏感信息。”简体中文提示。
- `secrets-scan.log`、`secrets-evidence-scan.log`：全仓库和本目录的 `gitleaks` 扫描，均报告 `no leaks found`。

## reviewer 关注点

- 既有断言未被削弱：`feature.diff` 直接展示两个既有冒烟脚本的上下文修改；`workflow.log` 和 `tests/e2e.sh` 的真实端到端输出保留原有检查结果。
- 仅导出当前选中文件和区间：专项冒烟先导出两个来源，再选择 `订单服务.log`；`browser-filtered-source.md` 只含该文件的两条命中和五条摘录行，且请求参数在 `smoke/smoke.log` 对应的脚本断言中核验。
- 同文件重叠区间去重：`cli-excerpt.md` 和 `browser-all-sources.md` 展示每条原始行只出现一次，共九条唯一原始行。
- 跨文件行号不串组：两个摘录按 `订单服务.log`、`队列任务.log` 分组，并分别保留各自的原始行号和来源标题。
- 默认不泄漏绝对路径：导出正文仅使用 basename；专项冒烟对真实输入目录做反泄漏断言，证据文本也已完成路径脱敏。
- 下载前确有简体中文敏感信息提示：截图展示页面隐私提示；`smoke-console.log` 和 `smoke/smoke.log` 保留每次下载前的完整确认文案：“下载的诊断摘录保留原始日志（日志原文），未自动脱敏，可能包含敏感信息（密码、令牌、个人信息或内部路径）。请在分享前人工检查并按需脱敏。是否继续下载？”。取消确认的首次操作发送零导出请求且产生零下载。
