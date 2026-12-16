# 筛选结果上下文浏览器验收记录

- 验收日期：2026-12-16（UTC）
- 冒烟命令：`bash scripts/smoke_result_context.sh`；结果：通过。真实程序在临时 JSONL 文件上验证了首尾边界、同时间戳多文件隔离、实时追加，以及轮转和截断后的不可用提示。
- 浏览器命令：`python3 tests/result_context_browser.py --binary "${CARGO_TARGET_DIR:-target}/debug/logloom" --artifact-dir tests/acceptance`；结果：通过。浏览器点击筛选结果后显示原始行号，明确标出命中行与邻近行；收起后原筛选仍保留。
- 真实追踪期间向 `worker.log` 追加记录后，网页可按原文件行号定位新记录；该文件的内容不会混入 `service.log` 上下文。
- 浏览器无控制台错误、页面异常或 HTTP 5xx 响应。
- 脱敏截图：`tests/acceptance/result-context-browser.png`。
