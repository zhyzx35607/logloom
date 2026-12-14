# Logloom

Logloom 是一款本地优先的日志排查工作台。无需把日志上传到云端：从命令行打开普通文本或 JSONL 日志，即可在浏览器中搜索、筛选、追踪实时日志并回看故障上下文。

## 功能亮点

- **快速定位**：全文搜索，按日志级别、时间范围、来源和 JSON 字段组合筛选。
- **掌握现场**：查看级别统计与时间分布，展开命中行前后文并跳回原始位置。
- **持续追踪**：跟随文件新增内容或接入标准输入；暂停浏览时仍会缓存新日志。
- **保留线索**：收藏日志行并添加备注，后续可从工作台或 CLI 检索。
- **比较与串联**：对比两次运行的日志差异；也可在网页中点击 `request_id` 或 `trace_id` 查看跨文件请求时间线，并跳回原始日志位置。
- **识别异常**：按消息模式聚合 ERROR、FATAL、CRITICAL 日志，并汇总 Python Traceback 和常见 Java 堆栈。
- **导出诊断**：按时间范围筛选多份日志，并导出带前后文的 Markdown 诊断报告。
- **本地运行**：网页服务绑定本机回环地址，日志在本机读取和处理。

## 安装与快速开始

需要已安装 Rust 工具链（含 Cargo）。从源码安装：

```sh
git clone https://github.com/zhyzx35607/logloom.git
cd logloom
cargo install --path .
```

安装后，直接打开一份日志：

```sh
logloom ./app.log
```

也可以不安装，克隆后用 Cargo 构建并启动：

```sh
cargo run --release -- ./app.log
```

命令会在本机启动工作台并尝试打开浏览器。若只想启动服务、不自动打开浏览器，可加 `--no-open`：

```sh
logloom ./app.log --no-open
```

## 常见用法

### 打开、筛选与追踪

一次打开一个或多个文本日志或 JSONL 文件。JSONL 每行一个 JSON 对象，时间、级别、消息及其他字段会尽可能识别并用于筛选。

```sh
logloom ./api.log ./worker.jsonl
```

也可将其他程序的输出通过标准输入送入工作台：

```sh
cat ./app.log | logloom -
docker logs -f my-service 2>&1 | logloom -
```

跟随文件末尾持续到达的新日志：

```sh
logloom --follow ./app.log ./worker.log
```

在工作台内可组合关键词、级别、时间、来源和 JSON 字段筛选；点击结果、时间峰值或收藏线索，可查看原始日志上下文。追踪期间可暂停页面更新，工作台仍会接收并缓存新日志；恢复后可回看新增内容，也可选择是否自动跟随最新日志。

### 命令行快速排查

按日志级别或时间范围筛选，并查看级别统计：

```sh
logloom --level ERROR ./app.jsonl
logloom --level-stats ./app.jsonl
logloom --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' ./app.jsonl
logloom --level ERROR --context-before 2 --context-after 3 ./app.jsonl
```

筛选命令可用 `--context-before` 和 `--context-after` 为每条命中日志显示同一来源文件中的相邻记录；上下文行按原始行号排列并标出来源与行号，命中行以 `>` 标记。上下文不会改变筛选命中数量；不指定这两个选项时，输出保持原样。

比较部署前后的日志，或将同一请求在多份日志中的记录串联起来：

```sh
logloom compare ./release-before.log ./release-after.log
logloom request-trail req-42 ./api.log ./worker.log
```

定位指定行的上下文、查看异常堆栈，或检索已保存的排查线索：

```sh
logloom context --file ./app.log --line 42 --before 10 --after 10
logloom stacktraces ./app.log
logloom bookmarks --file ./app.log --query 数据库
```

### 导出诊断报告

命令行可按时间范围和其他条件筛选多份日志，并将每条命中记录连同前后文导出为 Markdown 报告：

```sh
logloom diagnostic-export ./api.jsonl ./worker.log --output ./incident.md \
  --query '数据库连接失败' --level ERROR \
  --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' \
  --before 5 --after 2
```

`--output` 指定 Markdown 文件路径；可用 `--query`、`--level`、`--from` 和 `--to` 组合筛选。时间支持日期、ISO 8601 时间或 Unix 时间戳。`--before` 与 `--after` 分别设置每条命中日志附带的上下文行数，默认各 3 行；省略筛选条件时会导出全部匹配日志。报告包含筛选条件、匹配数量、来源、原始行号及日志内容。文件参数也可使用 `-` 从标准输入读取。

JSONL 文件可直接在工作台中使用搜索栏进行全文和字段筛选。常见 JSON 字段包括时间、级别、消息和请求编号；具体取值取决于日志格式。

### 导出筛选结果（JSONL / CSV）

需要机器可读的命中记录时，可用 `export` 导出 JSONL 或 CSV；支持关键词、级别、来源、时间范围及 JSON 字段和值组合筛选。时间支持日期、ISO 8601 时间或 Unix 时间戳：

```sh
logloom export ./api.jsonl ./worker.log --format jsonl --output ./errors.jsonl \
  --query '连接超时' --level ERROR --from '2026-12-10T09:00:00Z' --to '2026-12-10T10:00:00Z'
logloom export ./api.jsonl ./worker.log --format csv --output ./payments.csv \
  --source ./worker.log --field service --value payments
```

JSONL 每行是一条完整结构化记录；CSV 列为 `id`、`source`、`line_number`、`timestamp`、`level`、`message`、`raw` 和 `fields`。来源保留输入文件路径（标准输入显示为 `stdin`），行号是原文件行号；结果按输入文件及文件内原始顺序排列，不按时间重排。没有命中时命令仍成功，JSONL 文件为空，CSV 仍包含表头。

网页结果区也可选择 JSONL 或 CSV 下载；下载会使用当前关键词、级别、来源、时间和字段筛选，并包含所有匹配记录，而不只是当前显示的分页。

### 收藏线索与已保存搜索

在普通日志列表或实时追踪中，可收藏关键日志行、添加或修改中文备注，也可取消收藏。每条线索会保留来源、行号、时间、原始内容及附近日志快照；工作台可按日志级别或来源筛选，也可搜索文件名、日志内容和备注，并跳回原日志位置查看上下文。

线索默认保存在当前目录的 `.logloom-bookmarks.json`，重启后仍会保留；也可设置 `LOGLOOM_BOOKMARKS` 指定共享存储位置，工作台与 CLI 会读取同一份线索数据。CLI 支持按文件、级别和关键词筛选：

```sh
LOGLOOM_BOOKMARKS="$HOME/.local/share/logloom/bookmarks.json" logloom ./app.log
logloom bookmarks
logloom bookmarks --file ./app.log --query 数据库
logloom bookmarks --level ERROR
logloom bookmarks --json
```

工作台的“保存当前搜索”会记录关键词、级别和适用来源，便于重启后快速恢复。CLI 可列出、执行已保存的搜索，或通过 `LOGLOOM_SAVED_SEARCHES` 指定存储文件：

```sh
logloom saved-searches list
logloom saved-searches run '数据库连接失败' ./app.log
LOGLOOM_SAVED_SEARCHES="$HOME/.local/share/logloom/searches.json" logloom ./app.log
```

### 异常堆栈与请求排查

工作台会将常见 Python Traceback 和 Java 异常堆栈作为完整事件呈现，同时保留原始行号。可按摘要过滤、查看次数，或在 CLI 中导出事件：

```sh
logloom stacktraces ./worker.log
logloom stacktraces ./app.log --summary 'ValueError: invalid input'
logloom stacktraces ./app.log --json
```

### 错误日志分组

运行 `logloom ./app.log` 打开工作台，在结果区域的“错误日志”面板中查看分组。分组仅汇总当前已载入日志中的 `ERROR`、`FATAL` 和 `CRITICAL` 记录，按级别与规范化后的消息归并，并按出现次数从多到少排列。选择来源可限定分组范围；点击某个分组可筛选对应日志，再次点击当前分组或点击“清除筛选”可取消分组筛选。关键词、级别、时间和字段等其他筛选条件会与所选分组共同作用于结果。

规范化会移除可识别的时间戳、统一大小写和空白，并将可识别的请求编号替换为 `<request_id>`；普通业务数字（例如重试次数）会保留，避免把不同错误合并。分组展示该组首次出现的消息作为示例，并标出首次出现的来源、行号和时间。相同消息模式不一定代表相同故障根因，也不会替代对原始日志的检查。结果可查看来源和行号，并展开上下文检查原始日志。

查看某条错误的前后原文后，点击“返回错误分组”即可回到原来的分组筛选、展开状态和阅读位置。返回期间若切换来源或修改关键词、级别、时间、字段等筛选条件，旧阅读位置会失效，避免跳回不再对应的分组位置。

![错误日志分组面板](examples/error_groups/screenshots/error-groups.png)

![错误分组对应的原始日志上下文](examples/error_groups/screenshots/error-groups-context.png)

在仓库根目录运行以下命令，可构建 release 版本并对真实网页工作台执行 smoke 检查，同时生成本文引用的网页截图。需要 Rust 工具链（含 Cargo）、Python 3、Playwright for Python 和 Playwright Chromium：

```sh
python3 -m pip install playwright
python3 -m playwright install chromium
cargo build --release --bin logloom
python3 scripts/smoke_error_groups.py --screenshots-dir examples/error_groups/screenshots
python3 scripts/smoke_group_navigation.py
```

错误分组烟雾测试会启动 release 版工作台并用 Chromium 验证错误分组排序与计数、首次出现位置、来源筛选、分组结果定位、时间筛选和原始日志上下文；分组导航烟雾测试使用临时多屏日志验证查看原文后返回时恢复筛选、展开状态、目标分组和阅读位置，并确认切换来源或修改筛选后不会恢复旧位置。全部通过后会输出逐项 `PASS` 结果；错误分组脚本只在指定截图目录写入真实网页截图，分组导航脚本会自动清理临时日志。

按指定字段和值精确查找请求记录，适合递归排查目录中的多份日志。字段可来自 JSON 字段或文本键值；只有字段名和值都完全匹配才会命中，例如 `req-001` 不会匹配 `req-0010`，也不会命中仅在消息正文中提到该编号的记录。输出包含来源文件和原始行号，可据此回到对应日志位置：

```sh
logloom request --field request_id --value req-001 ./日志目录
```

可识别时间戳的匹配记录会按时间排列，缺少可识别时间戳的记录单独显示。输出的观测时间跨度只是已匹配日志中最早与最晚可识别时间戳之差，不代表请求的准确处理耗时，也不应替代日志中的业务耗时字段。

若要从 JSON 字段或常见文本键值（如 `request_id=req-42`、`trace_id=req-42`）自动识别编号并串联多个文件中的请求轨迹，可使用 `request-trail`。带可识别时间戳的事件按时间排列；无时间记录会单独显示，不推断先后关系：

```sh
logloom ./api.log ./worker.log
logloom request-trail req-42 ./api.log ./worker.log
logloom request-trail req-42 ./api.log ./worker.log --json
```

对非标准文本编号，可通过 `logloom request-trail --help` 查看 `--pattern` 参数。
查询没有命中时，文本输出会显示“没有找到匹配日志”；`--json` 输出仍会返回空的 `events` 和 `undated_events` 数组，便于脚本判断。

仓库还提供一个精简的真实 CLI 冒烟脚本。它会在临时目录创建多份日志，验证跨文件来源、时间排序、相似编号不误匹配以及无结果提示：

```sh
cargo build --release
python scripts/smoke_request_trace.py
```

#### 请求上下文快速排查

在仓库根目录运行以下命令，即可启动本地工作台并载入一份纯虚构的 JSONL 示例：

```sh
cargo run -- examples/request-context.jsonl
```

在日志列表中点击 `request_id=browser-smoke-42` 标签查看关联记录，再点击错误事件的“查看原日志上下文”回到原始行。网页关联只覆盖当前工作台已载入的日志记录；按明确的 `request_id` 或 `trace_id` 字段及完整值精确匹配，不会把消息正文中偶然出现的编号或相似编号 `browser-smoke-420` 纳入结果，并保留载入的原始顺序，不按时间戳重排。示例中该编号命中第 1、4、7 行，第 4 行是错误记录。

若只需在终端查找命中行，可运行：

```sh
cargo run -- request --field request_id --value browser-smoke-42 examples/request-context.jsonl
cargo run -- context --file examples/request-context.jsonl --line 4 --before 1 --after 1
```

#### 网页请求时间线演示

在普通日志结果中，`request_id`、`trace_id` 等已识别编号会显示为可点击标签。点击标签后，工作台会从当前已载入的来源中精确查找该编号，并保留日志载入顺序展示来源文件、原始行号和日志原文。点击某个事件的“查看原日志上下文”，即可回到对应日志位置查看前后文。编号按完整值匹配，因此 `demo-order-101` 不会误收 `demo-order-1010`；正文里偶然提到编号但没有标识字段的日志也不会被当作该请求。

仓库提供三份纯虚构、已脱敏的日志，覆盖正常请求、跨服务失败、相似编号干扰和无法解析的时间戳。先在仓库根目录构建 release 二进制，再运行演示脚本：

```sh
cargo build --release
python3 examples/request_timeline/run_demo.py
```

脚本使用 Python 标准库启动真实的 release 二进制（默认位于 `target/release/logloom`；设置了 `CARGO_TARGET_DIR` 时会使用对应目录），一次载入 `gateway.jsonl`、`orders.log` 和 `payments.jsonl`，并由 Logloom 尝试打开浏览器；无需安装 Python 依赖。打开工作台后，在日志列表中点击 `request_id=demo-order-101` 查看正常请求，或点击 `request_id=demo-order-205` 查看网关、订单和支付服务间的失败轨迹。相似编号 `demo-order-1010`、`demo-order-2050` 不会混入对应时间线；支付日志中无法解析的时间戳会列在“缺少可识别时间”分组，不参与排序。最后点击轨迹事件的“查看原日志上下文”，即可定位到来源文件的原始行及其上下文。若浏览器未自动打开，请使用终端中 Logloom 打印的本地地址。

演示日志路径也可直接传给工作台：

```sh
target/release/logloom examples/request_timeline/gateway.jsonl examples/request_timeline/orders.log examples/request_timeline/payments.jsonl
```

### 时间范围、级别与上下文

工作台的时间分布会同时显示日志总量和错误量，并标明按 UTC 对齐的时间范围与每个桶的宽度。粒度可自动选择，也可切换分钟或小时；无法解析时间戳的记录不计入时间桶，会单独统计并可切换查看。点击有日志的时间桶可筛选对应区间并定位原始日志；清除时间范围会取消桶筛选、恢复进入桶筛选前的时间范围，其他筛选条件仍保留。

可用脱敏演示样本运行时间峰值导航冒烟脚本：

```sh
bash scripts/smoke_time_spike_navigation.sh
```

命令行支持 ISO 8601 时间、日期和 Unix 时间戳：

```sh
logloom --level ERROR ./app.jsonl
logloom --level-stats ./app.jsonl
logloom --level WARN --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' ./app.jsonl
```

在网页普通日志结果和收藏线索中可打开目标行上下文，默认显示前后各 5 行；点击“扩大查看范围”可每次将前后范围各增加 5 行，最多各显示 100 行。CLI 可按原始文件行号直接查看；`--before` 与 `--after` 分别设置目标行前后的行数，默认各 10 行：

```sh
logloom context --file ./app.log --line 42 --before 10 --after 10
```

### 对比运行结果

`compare` 按级别和消息模式对比两次运行中的新增、消失、增多、减少及未变化日志组。默认归一化常见时间戳与请求编号，但保留其他数字；需要逐字比较时使用 `--no-normalize`：

```sh
logloom compare ./release-before.log ./release-after.log
logloom compare ./release-before.log ./release-after.log --no-normalize --json
```

网页工作台的“日志对比”页支持选择已载入来源或导入文件、筛选变化类型与级别、查看两侧原文及上下文，并导出 Markdown 排查清单。

## 数据与隐私

Logloom 在本机读取日志，并通过回环地址提供网页工作台，不会主动将日志发送到远程服务。收藏线索和已保存搜索分别默认保存在当前工作目录的 `.logloom-bookmarks.json` 与 `.logloom-saved-searches.json`；可用 `LOGLOOM_BOOKMARKS` 和 `LOGLOOM_SAVED_SEARCHES` 环境变量指定其他存储文件。

## CI 失败取证与恢复

本次修复针对提交 `52e4cbb9c89225fb107337fa0d488e59a87cf242` 的真实失败，而不是引用历史绿灯：

- 失败工作流：[CI run 49348596233](https://github.com/zhyzx35607/logloom/actions/runs/49348596233)，失败 Job：[rust 151863270821](https://github.com/zhyzx35607/logloom/actions/runs/49348596233/job/151863270821)。
- 失败步骤和命令：`测试` 步骤执行 `cargo test`；格式检查成功，后续 Clippy、发布构建和冒烟检查因前置失败而跳过。
- 认证 GitHub REST API 下载了该 Job 的完整日志。关键编译输出为：

  ```text
  error[E0425]: cannot find type `ErrorGroup` in this scope at src/main.rs:1520:84
  error[E0425]: cannot find function `matches_error_group` in this scope at src/main.rs:1484:34
  error[E0425]: cannot find function `matches_error_group` in this scope at src/main.rs:1511:46
  error[E0425]: cannot find function `error_groups` in this scope at src/main.rs:1525:5
  error: could not compile `logloom` (bin "logloom" test) due to 4 previous errors
  error: could not compile `logloom` (bin "logloom") due to 4 previous errors
  ##[error]Process completed with exit code 101.
  ```

根因是 `src/error_groups.rs` 仍在提交中，但模块声明和二进制入口导入被误删，导致 `cargo test` 编译二进制测试目标时找不到 `ErrorGroup`、`matches_error_group` 和 `error_groups`。修复恢复了 `src/lib.rs` 的 `pub mod error_groups;` 以及 `src/main.rs` 的对应导入；没有删除测试、断言或 CI 门禁。

### 一键恢复验证

先构建真实 CLI，再运行仓库提供的恢复脚本。脚本使用 `tests/fixtures/release-failure.jsonl`，把标准输出和错误输出完整保存到 `${TMPDIR}`，并断言筛选结果数量、原始行号和错误消息：

```sh
cargo build --release
bash scripts/smoke_ci_recovery.sh
```

也可以显式指定二进制和临时目录：

```sh
LOGLOOM_BIN="${CARGO_TARGET_DIR:-target}/release/logloom" \
TMPDIR="${TMPDIR:-/tmp}" \
bash scripts/smoke_ci_recovery.sh
```

成功时脚本输出结果文件路径，例如 `logloom-ci-recovery.<随机后缀>.log`；使用 `cat` 查看完整 CLI 输出。预期命中 1 条 `ERROR` 记录，即样例第 6 行“数据库连接池耗尽，等待连接超时 30 秒”。

## 开发与验证

```sh
cargo fmt --check
cargo test
cargo clippy -- -D warnings
cargo build --release
bash scripts/smoke_filtered_log_export.sh
bash scripts/smoke_log_context.sh
bash tests/e2e.sh target/release/logloom
bash scripts/smoke_ci_recovery.sh
python scripts/smoke_request_trace.py
```

`scripts/smoke_filtered_log_export.sh` 会验证筛选结果的 JSONL 与 CSV 导出、字段转义、原始顺序及无命中结果。
`scripts/smoke_log_context.sh` 会用临时日志文件运行 CLI，检查上下文边界、命中标记、来源文件与原始行号。
`tests/e2e.sh` 会在临时目录中运行真实 CLI 和本地工作台，验证命令输出与 HTTP 行为。
`scripts/smoke_ci_recovery.sh` 会使用真实 release CLI 查询脱敏样例并保存完整输出，专门复核本次 CI 回归修复。
