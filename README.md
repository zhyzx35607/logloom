# Logloom

Logloom 是一款本地优先的日志排查工作台。无需把日志上传到云端：从命令行打开普通文本或 JSONL 日志，即可在浏览器中搜索、筛选、追踪实时日志并回看故障上下文。

## 功能亮点

- **快速定位**：全文搜索，按日志级别、时间范围、来源和 JSON 字段组合筛选。
- **掌握现场**：查看级别统计与时间分布，展开命中行前后文并跳回原始位置。
- **持续追踪**：跟随文件新增内容或接入标准输入；暂停浏览时仍会缓存新日志。
- **保留线索**：收藏日志行并添加备注，后续可从工作台或 CLI 检索。
- **比较与串联**：对比两次运行的日志差异，或比较基准窗口与故障窗口的每分钟错误率；也可在网页中点击 `request_id` 或 `trace_id` 查看跨文件请求时间线，并跳回原始日志位置。
- **识别异常**：聚合 Python Traceback 和常见 Java 堆栈，查看摘要、次数与原始行号。
- **导出诊断**：按时间范围筛选多份日志，并导出带前后文的 Markdown 诊断报告。
- **本地运行**：网页服务绑定本机回环地址，日志在本机读取和处理。

## 安装与快速开始

需要先安装 Rust 稳定版工具链（包含 Cargo）和 Git。当前可从源码安装：

```sh
git clone https://github.com/zhyzx35607/logloom.git
cd logloom
cargo install --path .
```

安装完成后，在终端运行下面这一条命令即可启动本地工作台并打开日志：

```sh
logloom ./app.log
```

Logloom 会在终端显示本地访问地址，并尝试打开浏览器；若浏览器没有自动打开，请复制该地址手动访问。服务在前台运行，按 `Ctrl+C` 可停止。也可一次载入多个日志文件：

```sh
logloom ./api.log ./worker.jsonl
```

不想全局安装时，可在克隆后的仓库目录中用 Cargo 构建并启动：

```sh
cargo run --release -- ./app.log
```

首次运行会编译程序。若只想启动服务、不自动打开浏览器，可加 `--no-open`：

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
```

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

#### 网页请求时间线演示

在普通日志结果中，`request_id`、`trace_id` 等已识别编号会显示为可点击标签。点击标签后，工作台会从所有已载入来源中精确查找该编号，按可识别时间排列事件，并显示来源文件、原始行号和日志原文。点击某个事件的“查看原日志上下文”，即可回到对应日志位置查看前后文。编号按完整值匹配，因此 `demo-order-101` 不会误收 `demo-order-1010`；正文里偶然提到编号但没有标识字段的日志也不会被当作该请求。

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

工作台的时间分布会按日志跨度汇总数量和异常峰值；点击峰值可筛选对应时间段并定位原始日志。筛选条件可以组合使用，清除时间范围不会清除关键词或级别。命令行支持 ISO 8601 时间、日期和 Unix 时间戳：

```sh
logloom --level ERROR ./app.jsonl
logloom --level-stats ./app.jsonl
logloom --level WARN --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' ./app.jsonl
```

时间轴可切换为分钟粒度，查看每分钟的错误率变化；点击目标分钟可筛选对应日志并定位原始行，再打开前后文核对现场。

在网页结果、异常峰值和收藏线索中可打开目标行上下文；CLI 可按原始文件行号直接查看：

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

#### 比较故障前后的错误时段

先将包含两个时段的日志载入同一个工作台，再打开错误时段比较功能。分别设置代表正常情况的基准窗口和需要排查的故障窗口，然后查看各错误模式在两段时间中的错误数、每分钟错误率及变化量。两个窗口可以长短不同；系统会按各自时长折算错误率，避免直接比较不同长度时段的总数。

比较只统计级别为 `ERROR`、`FATAL` 或 `CRITICAL` 且带有可识别时间戳的日志；`WARN` 等其他级别以及缺少时间戳的日志不纳入结果。日志会按级别和消息模式归组，常见时间戳及请求、追踪编号会归一化，便于识别同类错误；结果仍保留原始日志位置，可据此回到日志列表查看上下文。

时间窗口包含起止边界。若按日期指定结束时间，会包含该日全天；若结束时间精确到分钟，会包含该分钟。每分钟错误率是该窗口错误数除以窗口分钟数的折算值，并非逐分钟时间序列。建议选择业务量和日志覆盖范围相近、且时间戳格式一致的基准与故障时段，以便解释比较结果。

## 数据与隐私

Logloom 在本机读取日志，并通过回环地址提供网页工作台，不会主动将日志发送到远程服务。收藏线索和已保存搜索分别默认保存在当前工作目录的 `.logloom-bookmarks.json` 与 `.logloom-saved-searches.json`；可用 `LOGLOOM_BOOKMARKS` 和 `LOGLOOM_SAVED_SEARCHES` 环境变量指定其他存储文件。

## 开发与验证

```sh
cargo fmt --check
cargo test
cargo clippy -- -D warnings
cargo build --release
bash tests/e2e.sh target/release/logloom
LOGLOOM_SMOKE_OUTPUT_DIR=docs/error-window-comparison/smoke \
  bash scripts/smoke_error_window_comparison.sh target/release/logloom
```

`tests/e2e.sh` 会在临时目录中运行真实 CLI 和本地工作台，验证命令输出与 HTTP 行为。
错误时段比较冒烟脚本使用固定的合成日志验证新增错误、速率上升与下降、不同长度窗口及浏览器展示；截图、JSON 结果、服务日志和逐阶段退出码保存在指定目录。
