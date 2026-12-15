# 请求时间线实测记录

## 实测环境与命令

实测日期：2026-12-13。所有命令均在仓库根目录执行。CI 工作流 `.github/workflows/ci.yml` 的 Rust job 设置 `CARGO_BUILD_JOBS=2`，以下按工作流顺序原样运行：

```sh
export CARGO_BUILD_JOBS=2
cargo fmt --check
cargo test
cargo clippy -- -D warnings
cargo build --release
bash tests/e2e.sh target/release/logloom
```

结果：五条命令全部通过。`cargo test` 的 49 项库测试、1 项主程序测试、1 项集成测试全部通过（共 51 项）；Clippy 无警告；真实 CLI 端到端验证通过。

随后用刚构建的 `target/release/logloom` 二进制加载三个示例日志文件并启动工作台，由 Playwright 驱动无头 Chromium 执行浏览器端到端测试。脚本默认加载这些示例：

```sh
python3 tests/request_timeline_browser.py --binary target/release/logloom --screenshot-dir docs/request-timeline/screenshots
```

实际输出：

```text
Demo passed: click and manual query returned 7 events; demo-order-2050 returned only payments.jsonl:4; context highlighted payments.jsonl:2.
Browser smoke passed: request timeline sorting, intervals, exact IDs, undated events, raw context, and empty re-query.
Screenshots: /data/factory-workspaces/auto-20261214-logloom-request-timeline/docs/request-timeline/screenshots
```

## 核验结果

- 点击示例日志结果中的 `request_id=demo-order-205` 后，查询框填入该编号并显示 7 条事件；清空后手动输入相同编号并点“查询轨迹”，仍得到相同的 7 条事件。
- 六条有时间事件按顺序对应原始日志：`gateway.jsonl:4`（10:16:00.000，收到新建订单请求）、`orders.log:3`（10:16:00.030，创建订单记录）、`orders.log:4`（10:16:00.100，调用支付服务授权）、`payments.jsonl:1`（10:16:00.120，开始支付授权）、`payments.jsonl:2`（10:16:00.220，模拟上游超时）、`gateway.jsonl:5`（10:16:00.250，下游调用失败）；另有 `payments.jsonl:3` 一条无可识别时间戳事件，单独显示并注明“不参与时间排序”。
- 手动查询近似编号 `demo-order-2050` 只返回 `payments.jsonl:4`，没有将它混入 `demo-order-205` 时间线。原始上下文视图也能看到该独立请求位于目标行之后。
- 点击失败事件的“查看原日志上下文”，工作台定位到 `payments.jsonl` 第 2 行；实测核对来源、行号、前后第 1 至 4 行原文及第 2 行高亮。浏览器回归还验证无匹配查询会清空旧事件并隐藏导出按钮。

## 浏览器截图

- 请求时间线（点击入口查询后，展示 7 条事件及时间顺序）：[request-timeline.png](screenshots/request-timeline.png)
- 原始日志上下文定位（高亮 `payments.jsonl` 第 2 行，并显示相似编号相邻行）：[request-timeline-context.png](screenshots/request-timeline-context.png)

## Round 2 复核记录

复核日期：2026-12-15。功能代码基线为提交 `bb59787aa620dc9dcf21855ca09dec72b20d654f`。该提交清单已包含 `scripts/smoke_request_timeline.sh`；此前交接摘要中“脚本不存在、未提交”的说法有误，现由提交清单与以下实际运行结果更正。运行时工作区另有尚未提交的 CI 工作流接线和 smoke 上下文断言增强；应用实现文件与 `bb59787` 一致。

本地按 `.github/workflows/ci.yml` 顺序执行，`CARGO_BUILD_JOBS=2`：

```sh
export CARGO_BUILD_JOBS=2
cargo fmt --check
cargo test
cargo clippy -- -D warnings
cargo build --release
bash scripts/smoke_request_timeline.sh
python3 scripts/smoke_log_context.py target/release/logloom
bash scripts/smoke_filtered_log_export.sh
python3 scripts/smoke_error_summary.py target/release/logloom
bash tests/e2e.sh target/release/logloom
```

以上命令全部通过。`cargo test` 共 79 项通过、0 项失败（库 68、主程序 5、集成测试 6）；格式检查、Clippy 零警告、release 构建、五项 smoke/E2E 命令均通过。

请求时间线 smoke 使用三个临时日志文件调用真实 CLI，并通过 JSON 和文本断言确认：

- 输入按乱序排列时，有时间事件跨文件升序为 `worker.log:1`（10:00:01）、`trace.log:2`（10:00:04）、`api.jsonl:1`（10:00:05）；来源文件和从 1 开始的原始行号均匹配。
- 同名 `request_id` 字段的相似值 `shared-170` 不会混入 `shared-17`；同值 `shared-17` 的 `trace_id` 只在指定 `trace_id` 时匹配，字段类型未串线。
- 没有可识别时间的 `api.jsonl:3` 保留在 `undated_events`，不参与时间排序。
- 每条返回事件的 `raw` 与来源文件对应原始行逐字相等；上下文输出保留 `api.jsonl:1–3` 的文件名、行号和原文，并将第 3 行标为目标行。
- 运行前后对三个输入日志计算 SHA-256 并校验一致，确认日志未被修改。

smoke 输出确认了上述排序、精确匹配、无时间记录、来源行号、原始上下文和输入完整性检查；结果为“请求时间线冒烟验证通过：原始日志内容未被修改”。

脱敏与密钥检查也通过：检查器扫描 65 个文件，0 项禁止文件或敏感/密钥命中；`gitleaks detect --source . --no-git --redact --exit-code 1` 报告 `no leaks found`；`git diff --check` 无差异格式问题。

### 前置验收门槛与处置

本任务在 `2026-12-15T03:06:22Z` 启动。复核 `/data/factory-state/backlog.json` 时，三项前置任务的 `issue`、`pr`、`acceptance`、`verification_result`、`passed_at` 均为空，因此不存在可提供的任务链接、完整验收通过结论或通过时间。下表如实列出任务台中可核实的完整状态；没有记录的验收信息标为缺失，而不以本任务的本地绿色检查代替。

| 前置任务 ID 与标题 | 启动时状态 / 开始时间 | 完整验收结论 / 通过时间 | 任务链接 |
| --- | --- | --- | --- |
| `ci-heal-xiaoxi-p0-full-green` — P0 全量修复、架构解耦与全绿回归 | `running`；开始于 `2026-12-15T02:37:53Z` | 无完整验收结论；`acceptance`、`verification_result`、`passed_at` 均为空；无通过时间 | `issue` / `pr` 均为空；无任务链接 |
| `craft-xiaoxi-workbuddy-provider` — 原生接入 ApiKeyCasa（千问4等顶配国模）与本机 WorkBuddy 多渠道路由及动态模型目录 | `pending`；未记录开始时间 | 无完整验收结论；`acceptance`、`verification_result`、`passed_at` 均为空；无通过时间 | `issue` / `pr` 均为空；无任务链接 |
| `craft-xiaoxi-social-flow-memory` — 群聊心流、情绪好感与群梗印象引擎 | `pending`；未记录开始时间 | 无完整验收结论；`acceptance`、`verification_result`、`passed_at` 均为空；无通过时间 | `issue` / `pr` 均为空；无任务链接 |

因此无法证明“验收通过后启动”条件已满足，必须暂停本单合入与部署。已在 `bb59787` 提前实施的功能改动不伪装为未实施，也不回退以抹除记录：功能与验证改动只保留在隔离分支；按任务要求推送分支仅作保存，不得合入主线或部署。须先补齐三项前置任务的可访问链接、完整验收结论和明确通过时间，再由负责人复核是否恢复本单。以上本地绿色检查不替代前置任务验收，也不代表本单最终 head SHA 的远端必需 CI 已通过。

## Round 3 复核记录

本轮基线为 `44e1514f97004009968de09709ceb5bcc13cb1bb`。核对工作区后，`web/app.js` 和 `web/style.css` 与基线一致、没有未提交差异；本轮唯一源码差异是 `scripts/smoke_request_timeline.py`：浏览器烟测改用 `text_content()` 读取收起详情中的原始日志，并以 `<summary>` 点击展开原始日志，避免把详情文本误读为空或把 `<summary>` 当作按钮。没有修改应用代码。

### 调度器前置门槛

于 `2026-12-15T18:12:24Z` 核验调度器 `/data/factory-state/ledger.json`、`backlog.json` 和 `active.json`。三项前置任务在 `backlog.missions` 中均无记录；账本中也没有可验证的完整验收 SHA 或 `passed_at`。只记录到 7 位缩写 `after_head`，不能视为完整 SHA。

| 前置任务 | 调度器状态与结束时间 | 账本验收证据 | 处置 |
| --- | --- | --- | --- |
| `ci-heal-xiaoxi-p0-full-green` | `done`；`2026-12-15T10:38:19Z` | `after_head=800a4ab`；CI `private` / conclusion `none`；无完整 SHA、验收结论或 `passed_at` | 未证明全绿，未释放 |
| `craft-xiaoxi-workbuddy-provider` | `failed`；`2026-12-15T13:29:00Z` | `after_head=9b6621e`；CI conclusion `none`；评审因默认 Base URL 不符合要求而拒绝；无完整 SHA 或 `passed_at` | 未通过，未释放 |
| `craft-xiaoxi-social-flow-memory` | `failed`；`2026-12-15T17:32:15Z` | `after_head=57fd2aa`；CI conclusion `none`；评审指出全量测试未完成；无完整 SHA 或 `passed_at` | 未通过，未释放 |

三项前置任务均缺少“完整全绿结论、对应完整 SHA、明确通过时间”，因此本任务继续保持未释放；本地全绿结果不替代前置验收。

### 本地验收

按 `.github/workflows/ci.yml` 中原有顺序执行全部命令，`CARGO_BUILD_JOBS=2`。证据完整保存在 `evidence/workflow-ci-local.log`；时间为 `2026-12-15T18:02:35Z` 至 `2026-12-15T18:06:13Z`，九条工作流命令全部 `rc=0`：

```sh
cargo fmt --check
cargo test
cargo clippy -- -D warnings
cargo build --release
bash scripts/smoke_request_timeline.sh
python3 scripts/smoke_log_context.py target/release/logloom
bash scripts/smoke_filtered_log_export.sh
python3 scripts/smoke_error_summary.py target/release/logloom
bash tests/e2e.sh target/release/logloom
```

`cargo test` 共 82 项通过、0 项失败（库 71、主程序 5、集成测试 6）；格式检查、Clippy 零警告、release 构建、请求时间线 smoke、其他三项 smoke 和 CLI E2E 均通过。

随后执行 `python3 scripts/smoke_request_timeline.py --screenshots-dir docs/request-timeline/screenshots`。最终结果于 `2026-12-15T18:08:27Z` 通过：CLI 和 Chromium 浏览器检查均验证字段精确匹配、相似编号隔离、稳定时间顺序、来源行号、无时间事件以及原始日志展开。日志 `evidence/browser-smoke-local.log` 保留了早期失败和修复后的最终通过结果；最终截图为时间线、展开原文和原始上下文三张，未保留失败诊断截图。

密钥扫描使用 `gitleaks detect --source . --no-git --redact --exit-code 1`，于 `2026-12-15T18:16:27Z` 完成并报告 `no leaks found`；完整输出保存在 `evidence/security-scan-local.log`。`desensitize_check`、`desensitization-check` 与 `detect-secrets` 执行文件在本环境不可用；因此不将其报告为已通过。提交前再次执行 `git diff --check`，并在交付记录中提供提交和推送 SHA。
