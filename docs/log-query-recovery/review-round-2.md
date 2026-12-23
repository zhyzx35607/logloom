# CI 格式失败复盘（第 2 轮）

## 官方失败运行

- Run：`#126`，Run ID `50234431826`；Job ID `154931898752`。
- Run 链接：<https://github.com/zhyzx35607/logloom/actions/runs/50234431826>。
- Job 链接：<https://github.com/zhyzx35607/logloom/actions/runs/50234431826/job/154931898752>。
- 失败 head SHA：`b5d7d2a07d17026451cf67aee40467bfd99d4178`。
- 失败步骤为“格式检查”，时间为 `2026-12-18T05:44:12Z` 至 `2026-12-18T05:44:15Z`，退出码为 1；该 SHA 对应的 `.github/workflows/ci.yml` 命令是 `cargo fmt --check`。
- 官方 job 页面片段只给出步骤失败和退出码，没有格式差异正文；证据保存在 `docs/log-query-recovery/evidence/official-failure.log`。取证时日志 API 返回匿名 rate limit `403`，直接日志页返回 `404`，因此不能把本地重放诊断称为官方日志中的首条异常。

## 同 SHA 本地复现

将上述 SHA 检出到独立 worktree 后，原样执行失败步骤：

```text
head_sha=b5d7d2a07d17026451cf67aee40467bfd99d4178
command=cargo fmt --check
exit_code=1
```

本地重放的首个有效 rustfmt 差异是 `src/lib.rs:20` 的模块声明顺序：`request_trace_html` 排在 `request_timeline` 前，而 rustfmt 要求其后。后续诊断还指出 `src/request_trace_html.rs` 的 import 顺序、函数签名和断言换行，以及 `src/cli.rs` 的 import 顺序和 `fs::write(...).map_err(...)` 换行。

首个有效本地诊断原文为：

```text
Diff in src/lib.rs:20:
-pub mod request_trace_html;
 pub mod request_timeline;
+pub mod request_trace_html;
```

这里的“首个有效异常”是 rustfmt 的首条格式差异，不是 Rust 编译器 panic 或测试断言失败。由于官方日志正文无法取得，官方层面可证实的首个异常仅为“格式检查”步骤退出码 1。

## 修复对应关系

在失败 SHA 上本地原样执行 `cargo fmt --check`（退出码 1）可重现三处文件的差异；官方 job 正文不可取，因此这些内容是本地重放诊断，不是官方日志原文：

- `src/lib.rs`：模块声明顺序将 `request_trace_html` 放在 `request_timeline` 前；当前整合树已按 rustfmt 要求排序。
- `src/request_trace_html.rs`：导入排序、`render_request_trail_html` 函数签名换行，以及 `matches!` / 测试断言换行；当前整合树均已格式化。
- `src/cli.rs`：`request_trace_html` 导入位置与 `fs::write(...).map_err(...)` 换行；当前整合树均已格式化。

根因是上述文件未满足 rustfmt，不是日志查询行为。整合树已有修复，且 `cargo fmt --check` 通过；因此本轮不再添加无关行为改动。失败 SHA 的日志查询恢复仍由 `scripts/smoke_log_query_recovery.py` 覆盖，检查文件与标准输入查询、错误事件和 JSONL 导出的原文及行号。

## 整合验证

- 在整合基线 `d1e95c0a7c1c13136f7fba23035842dc04002f3f` 上，按 `.github/workflows/ci.yml` 原顺序逐条运行全部 38 条 `run` 命令；截至 `2026-12-23`，格式、单元测试、Clippy、release 构建及所有 smoke/e2e 检查全部通过。
- 最新整合树的关键查询恢复命令 `python3 scripts/smoke_log_query_recovery.py target/release/logloom` 通过；真实 CLI 验证涵盖文件与标准输入查询、错误事件和 JSONL 导出。
