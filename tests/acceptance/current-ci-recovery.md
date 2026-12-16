# 当前 CI 故障恢复验收记录

- 日期：2026-12-16（UTC）。
- 独立验收结论：通过。此验收使用本地真实 Logloom CLI、服务端和 Chromium，独立于 GitHub CI 状态；日志为临时脱敏夹具，不含生产数据。
- 应用源代码：`73a511134ba150742790a0414dca8e3b72776481`；该版本已包含已保存搜索的可变绑定修复。验收脚本和记录随本次证据提交归档。
- 构建命令：`cargo build --release --bin logloom`，退出码 `0`。
- 验收命令：`LOGLOOM_BIN=/data/factory-tmp/auto-20261224-logloom-current-rust-failure/cargo-target/release/logloom bash scripts/smoke_current_ci_recovery.sh`，退出码 `0`。
- CLI 检查：保存关键词搜索、重跑已保存搜索并核对来源/行号、使用 `context` 展开命中行上下文，全部通过。
- 网页检查：Chromium `159.0.8154.6`；关键词筛选命中 `service.log:2`，展开/收起上下文时筛选保留，切换到 `worker.log` 后命中 `worker.log:2` 并正确展开上下文；浏览器错误和 HTTP 5xx 检查通过。
- 证据：真实命令输出见 `tests/acceptance/current-ci-recovery.log`；网页截图见 `tests/acceptance/current-ci-recovery.png`。
- 限制：只使用本地脱敏夹具和预装 Playwright/Chromium，不访问生产日志，也不下载浏览器。该验收验证日志查阅能力，不取代 GitHub runner 原始失败日志；后者的访问限制见 README。
- CI 失败日志验收状态：未完成。匿名官方日志 API 返回 HTTP `403 Must have admin rights to Repository.`，GitHub CLI 未登录且设备授权连接超时；访问尝试记录见 `tests/acceptance/current-ci-runner-log-access-attempt.log`。本地复现记录仍明确标记为非 runner 原始日志。
