# Logloom

Logloom 是一款本地优先的日志排查工作台。无需把日志上传到云端：从命令行打开普通文本或 JSONL 日志，即可在浏览器中搜索、筛选、追踪实时日志并回看故障上下文。

## 功能亮点

<<<<<<< HEAD
- **快速定位**：全文搜索，按日志级别、时间范围、来源和 JSON 字段组合筛选。
- **掌握现场**：查看级别统计与时间分布，展开命中行前后文并跳回原始位置。
- **持续追踪**：跟随文件新增内容或接入标准输入；暂停浏览时仍会缓存新日志。
- **保留线索**：收藏日志行并添加备注，后续可从工作台或 CLI 检索。
- **比较与串联**：对比两次运行的日志差异，或按请求编号汇总跨文件轨迹。
- **识别异常**：聚合 Python Traceback 和常见 Java 堆栈，查看摘要、次数与原始行号。
- **本地运行**：网页服务绑定本机回环地址，日志在本机读取和处理。
=======
- 自动识别普通文本日志和逐行 JSON 日志（JSONL），支持一次打开多个文件。
- 全文搜索，并按时间范围、日志级别和 JSON 字段筛选。
- 将关键词、日志级别和文件范围保存为命名搜索，可重命名、删除或一键恢复筛选条件。
- 按 DEBUG、INFO、WARN、ERROR 等级筛选，并统计当前文件或时间范围内各级别的日志数量。
- 汇总时间段内的日志密度和级别分布，突出异常峰值；从搜索结果、异常峰值或书签可直接展开目标行前后的日志，并逐步扩大范围。
- 在可点击的时间分布概览中查看日志密度，选择异常时段即可筛出该时段日志并查看上下文。
- 在命令行按起始时间和结束时间筛选带时间戳的日志，支持文件、多个文件和标准输入。
- 展开任意命中项，查看它前后的日志行。
- 使用 `--follow` 追踪正在增长的日志文件；暂停时缓存新行，继续后可回看现场。
- 按关键词、日志级别和来源筛选实时日志，显示新增行数，并可选择是否跟随最新内容。
- 在普通日志和实时日志中收藏关键行、添加中文备注或取消收藏；书签保留文件、行号、时间和收藏时的上下文。
- 在独立的“排查线索”页按日志级别、来源或关键词筛选收藏内容；点击线索可跳回对应原文行，也可用 CLI 查看线索。
- 对比两份运行日志，按级别和消息归组统计新增、消失及次数变化，并展开查看两侧原文和文件位置。
- 聚合异常关键词，快速定位错误和故障信息。
- 自动把 Python Traceback 和常见 Java 异常堆栈合并为一条多行事件，保留首行、末行和每一条原始行号。
- 在多行事件视图中折叠或展开完整堆栈，按异常摘要筛选并查看每次出现次数；搜索堆栈内部函数名会返回所属事件。
- 将搜索结果导出，并在浏览器中保留最近打开记录。
- 本地 HTTP 服务仅供本机工作台使用，日志不需要上传到远程服务。
>>>>>>> a0be37c (feat: 新增日志书签级别筛选与重启回看验证)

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

在工作台内可组合关键词、级别、时间、来源和 JSON 字段筛选；点击结果、时间峰值或收藏线索，可查看原始日志上下文。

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

<<<<<<< HEAD
定位指定行的上下文、查看异常堆栈，或检索已保存的排查线索：

```sh
logloom context --file ./app.log --line 42 --before 10 --after 10
logloom stacktraces ./app.log
=======
在工作台中按“暂停”可暂缓页面更新；追踪仍会接收并缓存新日志，页面会累计显示新增行数。点击“继续”后可查看缓存内容。启用“跟随最新”时，新日志到达后页面自动滚到最新位置；关闭后可留在当前位置回看。关键词、级别和来源筛选可与实时追踪同时使用。

### 收藏日志与查看排查线索

在普通日志列表或实时追踪中新日志行上选择“收藏”，可同时填写一条备注；之后可修改备注或取消收藏。每条线索会保存日志来源、行号、时间、原始内容及附近日志快照。打开工作台侧栏的“排查线索”，可按日志级别或来源筛选，也可搜索文件名、日志内容和备注。点击线索卡片上的“回到原日志位置”，工作台会返回日志视图并定位到被收藏的原文行；线索也可展开前后上下文并继续扩大范围。

线索默认保存在启动命令所在目录的 `.logloom-bookmarks.json`，重启工作台后仍会保留。可通过 `LOGLOOM_BOOKMARKS` 指定其他持久化文件，工作台和 CLI 会读取同一份线索数据：

```sh
LOGLOOM_BOOKMARKS="$HOME/.local/share/logloom/bookmarks.json" logloom ./app.log
```

在终端查看全部线索，或按级别、文件和关键词筛选：

```sh
logloom bookmarks
>>>>>>> a0be37c (feat: 新增日志书签级别筛选与重启回看验证)
logloom bookmarks --file ./app.log --query 数据库
logloom bookmarks --level ERROR
logloom bookmarks --file ./app.log --level ERROR --query 数据库
```

JSONL 文件可直接在工作台中使用搜索栏进行全文和字段筛选。常见 JSON 字段包括时间、级别、消息和请求编号；具体取值取决于日志格式。

### 收藏线索与已保存搜索

在工作台中可为日志行添加收藏和备注，线索会保留来源、行号及附近内容。默认保存在当前目录的 `.logloom-bookmarks.json`，也可设置 `LOGLOOM_BOOKMARKS` 指定共享存储位置：

```sh
LOGLOOM_BOOKMARKS="$HOME/.local/share/logloom/bookmarks.json" logloom ./app.log
logloom bookmarks
logloom bookmarks --file ./app.log --query 数据库
logloom bookmarks --json
```

工作台的“保存当前搜索”会记录关键词、级别和适用来源，便于重启后快速恢复。CLI 可列出、执行已保存的搜索，或通过 `LOGLOOM_SAVED_SEARCHES` 指定存储文件：

```sh
logloom saved-searches list
logloom saved-searches run '数据库连接失败' ./app.log
LOGLOOM_SAVED_SEARCHES="$HOME/.local/share/logloom/searches.json" logloom ./app.log
```

### 异常堆栈与请求轨迹

工作台会将常见 Python Traceback 和 Java 异常堆栈作为完整事件呈现，同时保留原始行号。可按摘要过滤、查看次数，或在 CLI 中导出事件：

```sh
logloom stacktraces ./worker.log
logloom stacktraces ./app.log --summary 'ValueError: invalid input'
logloom stacktraces ./app.log --json
```

请求轨迹会从 JSON 字段或常见文本键值（如 `request_id=req-42`、`trace_id=req-42`）中查找编号，并合并多个文件内的匹配记录。带可识别时间戳的事件按时间排列；无时间记录会单独显示，不推断先后关系：

```sh
logloom ./api.log ./worker.log
logloom request-trail req-42 ./api.log ./worker.log
logloom request-trail req-42 ./api.log ./worker.log --json
```

对非标准文本编号，可通过 `logloom request-trail --help` 查看 `--pattern` 参数。

### 时间范围、级别与上下文

工作台的时间分布会按日志跨度汇总数量和异常峰值；点击峰值可筛选对应时间段并定位原始日志。筛选条件可以组合使用，清除时间范围不会清除关键词或级别。命令行支持 ISO 8601 时间、日期和 Unix 时间戳：

```sh
logloom --level ERROR ./app.jsonl
logloom --level-stats ./app.jsonl
logloom --level WARN --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' ./app.jsonl
```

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

## 数据与隐私

Logloom 在本机读取日志，并通过回环地址提供网页工作台，不会主动将日志发送到远程服务。收藏线索和已保存搜索分别默认保存在当前工作目录的 `.logloom-bookmarks.json` 与 `.logloom-saved-searches.json`；可用 `LOGLOOM_BOOKMARKS` 和 `LOGLOOM_SAVED_SEARCHES` 环境变量指定其他存储文件。

## 开发与验证

```sh
cargo fmt --check
cargo test
cargo clippy -- -D warnings
cargo build --release
bash tests/e2e.sh target/release/logloom
```

`tests/e2e.sh` 会在临时目录中运行真实 CLI 和本地工作台，验证命令输出与 HTTP 行为。
