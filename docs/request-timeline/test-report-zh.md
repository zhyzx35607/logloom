# 请求时间线实测记录

实测日期：2026-12-14。所有命令均在仓库根目录运行。`.github/workflows/ci.yml` 对 PR 指向 `main` 和所有分支推送触发，Rust job 的 `timeout-minutes` 为 6，`CARGO_BUILD_JOBS=2`。

## CI 命令与结果

按工作流原顺序逐条执行，命令及退出码如下：

```sh
export CARGO_BUILD_JOBS=2
cargo fmt --check                                      # 退出码 0
cargo test                                             # 退出码 0：57 项通过
cargo clippy -- -D warnings                           # 退出码 0
cargo build --release                                 # 退出码 0
bash tests/e2e.sh target/release/logloom              # 退出码 0
```

测试汇总：53 项库测试、3 项主程序测试、1 项集成测试全部通过；Clippy 无警告；release 构建成功。真实 release 二进制的端到端检查验证了请求轨迹 CLI、日志分析网页工作台等已有路径。

## 真实二进制与浏览器

运行命令：

```sh
bash scripts/smoke_request_journey.sh
```

退出码：`0`。脚本构建并启动真实的 `target/release/logloom`，生成临时 API 与 worker 日志，并由 Playwright Chromium 验证：

- 精确 `request_id` 查询命中 API 与 worker 的跨文件事件，按时间排列，且不混入前缀相似编号或仅含 `trace_id` 的记录。
- 从同一日志结果切换到 `trace_id` 后只按该字段精确匹配；包含 trace-only 事件，但仍排除相似编号，未放宽匹配。
- 无时间戳事件单独分组，并明确显示“不参与时间排序”。
- 点击原始错误事件的“查看原日志上下文”定位到 `api.jsonl` 第 2 行；来源、行号、前后原文和高亮位置正确，错误原文 `original database failure text` 保持不变。

## 脱敏与差异证据

以下工作区文件扫描和 Git 历史扫描均退出码 `0`，结果均为 `no leaks found`：

```sh
gitleaks detect --source . --no-git --redact --report-format json --report-path /tmp/logloom-gitleaks-working-tree.json
gitleaks detect --source . --redact --report-format json --report-path /tmp/logloom-gitleaks-history.json
```

`e62fe9d` 的完整零上下文文本差异（431 行，含该提交全部文本增删行）附于 `docs/request-timeline/e62fe9d-text-diff.patch`；PNG 为二进制，故不纳入文本差异。可用以下命令重新生成并核对既有测试改动：

```sh
git show --format= --no-ext-diff --no-color --unified=0 e62fe9d -- . ':(exclude)**/*.png'
```

## CI 状态说明

`e62fe9d` 当时的工作流只对推送到 `main` 或目标分支为 `main` 的 PR 触发；该提交位于 `ai/auto-20261214-logloom-request-journey` 功能分支，因此单独推送不会触发 CI。按该分支的 Actions 运行记录，未找到 `e62fe9d` 对应的运行，不能声称该提交有托管运行或绿色结论；其托管状态为 `none`。当前环境没有 GitHub CLI 登录态，Actions API 查询受限（HTTP 403）；公开运行页面可核验后续提交的结果。本轮将 `push.branches` 明确设为 `['**']`，确保所有分支推送触发；保留 `pull_request: branches: [main]`、手动触发和 6 分钟超时。先前提交 `44a918b` 的推送已触发 CI #47：状态 `Success`，总耗时 56 秒（`rust` job 为 53 秒）。运行有一条 `actions/checkout@v4` 的 Node.js 20 弃用警告，但工作流状态为成功。
