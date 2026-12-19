# Round 2 审查证据

所有日志与下载样本均由合成日志生成；运行目录、临时目录及机器绝对路径已脱敏。

- `feature.diff`：功能提交 `54f4da2` 的完整差异（零上下文行），包含既有测试调整及 CLI/API/Web 导出入口。
- `workflow.log`：`.github/workflows/ci.yml` 中 24 条命令的完整本地输出，全部通过。
- `smoke-console.log`：发布版 ELF 二进制信息、SHA-256 与真实 CLI/浏览器下载烟测完整输出。
- `smoke/browser.png`：首次下载前的浏览器截图，显示当前筛选条件、前后文窗口及简体中文隐私提示。
- `smoke/smoke.log`：验证取消确认不触发请求/下载、确认后下载、筛选条件传递、错误计数与原始输入未改变。
- `smoke/cli-excerpt.md`、`smoke/browser-all-sources.md`、`smoke/browser-filtered-source.md`：可逐行核验的摘录；覆盖当前筛选范围、重叠区间合并去重、跨文件同名行号、中文及 Markdown 特殊字符、默认不含机器绝对路径，且 CLI 与浏览器完整导出字节一致。
- `secrets-scan.log`、`secrets-evidence-scan.log`：全仓库及证据目录的脱敏密钥扫描均报告未发现泄漏。
