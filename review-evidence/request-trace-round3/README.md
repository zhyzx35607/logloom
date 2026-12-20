# 请求轨迹 Round 3 复审证据

## 两次提交完整差异

- 基线：`e2120eb`（Round 3 之前的 `origin/main`）。
- 第一次提交：`75c813f`，增加 CLI/网页自定义字段精确匹配、接口查询及文档。
- 第二次提交：`3d6c927`，修复 Markdown 时间线格式，并调整关联入口回归断言。
- `feature.diff` 是 `git diff --binary --full-index --no-ext-diff --unified=3 e2120eb..3d6c927` 的完整输出，覆盖两次提交中的 8 个文件、193 行新增和 31 行删除。补丁不包含本 Round 3 当前新增的浏览器断言；那部分是独立的测试补强。

## 复审要点

- **既有测试未削弱**：`feature.diff` 显示 `tests/request_trail_smoke.rs` 保留原 CLI 轨迹断言并新增字段选择器和互斥错误覆盖；`tests/e2e.sh` 仍验证网页关联入口、API 与来源定位，只同步了新增 `field: ''` 参数。CLI 原有人类可读/JSON 查询和请求/追踪类型验证继续保留。
- **CLI 注册**：`src/cli.rs` 将 `--field` 注册到 `request-trail`/`request-timeline`，验证空字段和选择器互斥，并调用字段查询；帮助同步解释字段、类型与正则规则。`src/main.rs` 添加相同参数说明。
- **网页查询与下载**：`src/main.rs` 的 `/api/request-trail` 接受 `field` 并拒绝冲突参数；`web/index.html` 增加自定义字段输入；`web/app.js` 发送字段查询、显示查询类型/无结果中文提示，并仅在有结果时提供 Markdown 下载。
- **README**：记录命令选项、嵌套 JSON 点路径示例、网页功能和运行测试的方式。
- **真实场景覆盖**：`scripts/smoke_request_timeline.py` 经真实 CLI、HTTP 服务和 Playwright 浏览器检查跨文件精确匹配、相似值排除、自定义字段、缺失时间事件、来源文件/行号、中文无结果提示、无结果隐藏下载按钮及 `.md` 下载内容。Round 3 新增的浏览器断言在工作区改动中显式核对自定义字段跨文件结果和无结果状态，不替代既有断言。

## 验证

CI 命令按 `.github/workflows/ci.yml` 中的顺序在本地运行；最终提交 SHA 对应的完整日志保存在仓库外 `/tmp/logloom-ci-<HEAD_SHA>.log`，避免把未验证的输出提交进仓库。全仓库与本证据目录均需通过 `gitleaks`，变更需通过 `git diff --check`。
