# 匹配日志前后文 Round 2 审查证据

本轮只补充审查证据，不重写已有上下文功能。所有运行使用真实 `target/release/logloom`、本地 HTTP 服务及 Chromium；输入全部为脚本内合成日志。

## 实际差异与范围

- 功能基线：`fd7e2eac23d186d8138c42963cb77650472757a3`。
- 原功能提交：`06350d2e97e0a759042c98ee784798f8d63040e3`，修改 `README.md`、`src/main.rs` 和下列两个冒烟脚本。
- [`feature.diff`](feature.diff) 是上述两个提交之间 **三个代码文件的完整原始差异**，不含 `README.md`，也不是本轮证据提交的差异。已用 `git diff ... | cmp` 核对一致。
- `src/main.rs` 的实际生产改动仅为标准输入来源名避让：新增 `unique_stdin_source`，默认仍为 `stdin`；显式文件名占用时选 `stdin#1`、`stdin#2` 等。同步载入、来源代次表、后台标准输入线程使用同一个名称。新增单测覆盖无冲突、一次冲突和连续冲突。未更改筛选默认值、窗口合并算法、前端或 `/api/context`。
- `scripts/smoke_log_match_context.py` 从原实现迁为 8 行兼容入口，调用 `smoke_match_context.main`；旧调用方式仍可用。`scripts/smoke_match_context.py` 承接原 CLI/浏览器断言，并增加重复位置、空行、异常堆栈及标准输入冲突覆盖。
- 原提交的 `README.md` 澄清 CLI 的 `>` 与网页“匹配结果”标记、上下文默认值为 `0`、同来源限制，补充可运行示例及冒烟入口；没有新增生产接口。
- **本轮提交**不改 `src/main.rs`、兼容入口或工作流，只给新冒烟脚本增加 `browser-checks.json`、收起截图和状态记录（浏览器错误检查通过后才记成功），并加入本目录的实际输出、截图、迁移对照及访问范围核对。

可复核的 Git 命令：

```sh
git show --stat 06350d2e97e0a759042c98ee784798f8d63040e3
git diff fd7e2eac23d186d8138c42963cb77650472757a3 06350d2e97e0a759042c98ee784798f8d63040e3 -- src/main.rs scripts/smoke_log_match_context.py scripts/smoke_match_context.py
git diff 06350d2e97e0a759042c98ee784798f8d63040e3 HEAD -- scripts/smoke_match_context.py review-evidence/match-context-round2
```

## 两个冒烟脚本的断言迁移对照

旧列指基线的 `scripts/smoke_log_match_context.py`；新列指 `scripts/smoke_match_context.py`。不是删除旧覆盖后只测新功能。

| 原断言 / 场景 | 迁移后的断言及本轮实际证据 | 保留或加强之处 |
| --- | --- | --- |
| `default-match-only`：无上下文参数时只有两条匹配行 | [`cli/default-matches.json`](cli/default-matches.json) | 精确比较 service 第 3、4 行，保持无 `>` 的原格式；比较来源集合还包含 worker，防止额外串入 worker 行。 |
| `overlapping-context`：相邻命中的窗口合并 | [`cli/merged-context.json`](cli/merged-context.json) | 完整有序结果恰为 service 第 2–5 行，3、4 行标 `>`；交叠行各输出一次。 |
| `head-bound`：文件头截断 | [`cli/head-boundary.json`](cli/head-boundary.json) | 第 1 行命中时恰为 service 第 1–3 行，无越界补行。 |
| `tail-bound`：文件尾截断 | [`cli/tail-boundary.json`](cli/tail-boundary.json) | 第 4 行命中时恰为 worker 第 2–4 行。 |
| `source-isolation`：多文件边界 | [`cli/source-isolation.json`](cli/source-isolation.json) | 恰为 service 第 6、7 行及 worker 第 2、3、4 行；第 1 行 sentinel 不在完整结果中，保留旧单独排除断言的语义。 |
| 浏览器命中来源、行号、标题、7 行原文、唯一当前行高亮 | [`browser-checks.json`](browser-checks.json)、展开截图 | 保留逐行行号和原文相等断言。旧 `.is-match` 数量为 1 的独立断言由单元素严格定位器 `to_have_text(SERVICE_LINES[2])` 继续约束，多高亮元素同样失败。 |
| 浏览器查询 `BROWSER_TARGET` 后有两张结果卡 | `run_browser` 先选 ERROR，再查询；精确断言 `#3`、`#4` | 新 worker 样本特意也含该词但级别为 INFO，证明确有级别筛选，而非样本碰巧没有其他匹配。 |
| 控制台、页面异常、HTTP 5xx 均为空 | [`browser-errors.json`](browser-errors.json) | 三项仍检查，任一非空即失败；不是仅保存截图。 |
| 新增：相同正文的不同来源位置与空行 | [`cli/repeated-positions-and-blank-line.json`](cli/repeated-positions-and-blank-line.json) | 完全相同文本在 `duplicates.log:2`、`:4`、`mirror.log:2` 三处都保留，空白原始第 3 行也保留。去重按来源位置而非正文。 |
| 新增：标准输入与名为 stdin 的文件 | [`cli/stdin-source-isolation.json`](cli/stdin-source-isolation.json) | 文件 `stdin` 和管道 `stdin#1` 分别保留各自 1–3 行，不相互混入。 |
| 新增：异常堆栈与收起状态 | [`cli/exception-stack-context.json`](cli/exception-stack-context.json)、浏览器核对 | CLI 保留物理行及其上下文；网页完整显示第 2–5 行堆栈和第 1、6 行邻近日志；收起不清空筛选或结果。 |

8 份 CLI 结果的 `exit_code` 均为 `0`、`stderr` 为空、`comparison.passed` 为 `true`；每份同时保存实际 `argv`、`stdout`、`expected` 和 `actual`，而非手工拼出的通过结论。

## 正式 CLI 帮助与运行输出

- [`logloom-help.txt`](logloom-help.txt)：直接运行 `target/release/logloom --help` 保存的完整帮助，包含前后文参数、别名、筛选搭配要求和示例。
- [`cli-run.txt`](cli-run.txt)：实际 stdout 的易读摘录，依次展示默认仅命中、重叠合并、重复文本及 stdin 隔离。未使用上下文参数时只有两条匹配行；启用前后各 1 行后才出现 `>` 和邻近原文。
- 各命令在脚本生成的临时 `runtime` 中执行，二进制实际按绝对路径调用；证据统一显示仓库相对二进制路径。stdin 内容直接取 `STDIN_PIPE_LINES` 传给 `subprocess.run(input=...)`，不存在未提供的管道输入文件。

## 真实本地服务与浏览器核对

冒烟脚本启动正式产物，显式传入六个样本文件、`--follow --no-open`，从真实启动输出取得回环地址后用 Playwright 操作页面；没有 mock 搜索或上下文接口。仅 favicon 请求返回空响应。[`server-startup.json`](server-startup.json) 和 [`server-output.txt`](server-output.txt) 保存启动结果；回环地址和临时绝对路径已脱敏，截图为真实结果卡。

1. **展开**：ERROR + `BROWSER_TARGET` 得到两条结果。展开 `service.log #3`，显示第 1–7 行原文；第 3 行标为“匹配结果”，来源和原始行号正确，`aria-expanded=true`。

   ![真实本地服务：错误匹配行展开](screenshots/error-match-context.png)

2. **收起**：再次点击同一卡片，`aria-expanded=false`、上下文标题数量为 0；查询仍为 `BROWSER_TARGET`、级别仍为 ERROR、结果仍为 2 条。截图中的原卡来源和第 3 行均保留。

   ![真实本地服务：同一错误匹配行收起](screenshots/error-match-context-collapsed.png)

3. **异常现场**：异常摘要展开后保留第 2–5 行四条堆栈原文，以及之前第 1 行、之后第 6 行日志。

   ![真实本地服务：完整异常堆栈与事件前后日志](screenshots/exception-stack-context.png)

本轮已实际打开三张截图逐项目视核对；机器核对见 [`browser-checks.json`](browser-checks.json)，状态为 `passed`；控制台异常、页面异常和 HTTP 5xx 三组记录均为空。

## 多文件隔离、文件访问与输入完整性

- 静态差异：`src/main.rs` 仍只遍历 `options.paths`，对显式输入做规范化、去重及 `File::open`；新增来源避让只比较字符串，不枚举目录、不读取候选路径。`/api/context` 仍从已载入的 `state.store` / `context_for_line` 取记录，没有按请求的 `source` 打开文件。
- 动态补证见 [`access-scope.json`](access-scope.json)：另启真实 release 服务，仅载入六个显式样本；在其工作目录和上层目录另建确实存在、未传入的文件。正向请求 service 第 3 行、前后各 100 行，只返回该来源的第 1–7 行。
- 对未载入的相对文件名、现存文件绝对路径、`../outside.log` 分别请求上下文，均为 HTTP 200 且 `results=[]`；搜索它们独有的 sentinel 也返回 `total=0`。记录包含实际参数、返回体和载入 argv；绝对临时目录替换为 `<runtime>`。该证据证明这些上下文请求不会新增文件读取范围，**不声称操作系统级沙箱保证**。
- [`summary.json`](summary.json) 记录六个样本在 CLI 前、CLI 后、浏览器运行后完整 SHA-256，均一致；访问范围补证的八个输入（含未载入文件）前后哈希也一致。位置去重、多文件窗口及 stdin 隔离的结果见前述精确行列表。

## 复现与完整工作流

本地已安装 Python Playwright 1.65.3 和可运行的 Chromium。以下命令不会替换正式产物为 mock，也不会在脚本中偷偷构建二进制：

```sh
cargo build --release
target/release/logloom --help
python3 scripts/smoke_match_context.py --bin target/release/logloom --artifact-dir /tmp/logloom-match-context-review
python3 scripts/smoke_log_match_context.py --bin target/release/logloom --artifact-dir /tmp/logloom-match-context-compat
```

本轮已实际执行上面两个入口，均输出“匹配上下文检查通过”；旧的 8 行兼容入口调用新实现没有回归。

[`workflow.log`](workflow.log) 是本轮补证期间已逐条成功执行 `.github/workflows/ci.yml` 全部 25 个 `run:` 命令的脱敏输出，包括 fmt、测试、Clippy、release 构建及所有既有冒烟/E2E。它不是最终证据提交的 SHA 验证记录。

提交本轮证据后，仍须在最终提交上按 YAML 顺序原样执行全部 25 条命令，不跳过或改写；保持工作流的 `CARGO_BUILD_JOBS=2`，清除本机继承的 `CARGO_TARGET_DIR`，以使用默认 `target/`。最终完整 SHA、每条命令和输出写入仓库外 `/tmp/logloom-ci-<HEAD_SHA>.log`，交付时报告确切路径和 `ALL CI COMMANDS PASSED`，避免用父提交的结果冒充最终提交结果。

## 密钥与脱敏检查

`secrets-scan.log` 保存仓库历史密钥扫描；`secrets-evidence-scan.log` 必须使用 `gitleaks detect --no-git --no-banner --redact --source review-evidence/match-context-round2` 扫描本目录实际文件（包括未提交证据），而不是仅再次扫描 Git 历史。提交前还扫描暂存补丁，并核对临时路径、真实服务地址、私钥和常见令牌模式。扫描日志已去除终端颜色，临时路径已脱敏；不将生产日志、浏览器缓存或运行时样本目录纳入提交。

本轮两次 `gitleaks` 均报告 `no leaks found`；[`desensitization-check.log`](desensitization-check.log) 记录了工作区绝对路径、带数值端口的回环 URL、私钥和常见令牌模式核对，均无命中。
