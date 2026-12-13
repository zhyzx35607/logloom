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
