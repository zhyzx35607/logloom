# Run #126 失败分析

- 失败提交：`b5d7d2a07d17026451cf67aee40467bfd99d4178`（请求追踪 HTML 功能提交）。
- 官方记录：GitHub Actions Run `#126`，Run ID `50234431826`，Job ID `154931898752`；官方页面确认首个失败步骤是“格式检查”，退出码为 1，后续“测试”“Clippy”“发布构建”均跳过。页面摘录见 `official-failure.log`。
- 原始失败命令：`cargo fmt --check`。官方完整日志正文匿名请求时得到 API `403`（rate limit exhausted），直接步骤日志页返回 `404`，且当前环境没有 GitHub CLI 登录态；所以无法诚实补交官方原始日志全文。`run-126-local-reproduction.log` 是从失败 SHA 的干净源码树重跑同一命令得到的完整**本地复现日志**，不能冒充官方日志。
- 首个有效异常：不是编译器异常或 Rust 测试断言，而是 `cargo fmt --check` 首个差异指出 `src/lib.rs:20` 的 `request_trace_html` 与 `request_timeline` 模块声明顺序不符合 rustfmt。其余差异同属格式不合规，涉及 Rust 导入排序、函数签名换行、`matches!` 换行、测试断言换行及 `map_err` 闭包换行。
- 最小修复：`run-126-minimal-rustfmt-fix.diff` 对应日志中的每个格式差异，全部由 rustfmt 生成；没有改动业务逻辑。对失败 SHA 应用该格式修复后，`cargo fmt --check` 通过。当前分支已继续演进，当前工作树的 `cargo fmt --check` 也通过，因此不把旧提交的补丁重复套到已变化的源码上。
- 取证边界：本地完整复现记录及最小修复 diff 与官方状态摘录分开保存；没有写入 Cookie、会话头、访问令牌或客户端 IP。
