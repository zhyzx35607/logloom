# Logloom

Logloom 是一款本地优先的日志排查工作台。运行一条命令即可打开普通文本日志、JSONL 文件或标准输入流，在浏览器中搜索、筛选和查看日志上下文。

## 功能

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
- 在独立的“排查线索”页按文件或关键词筛选收藏内容，并跳回对应日志位置；也可用 CLI 查看线索。
- 对比两份运行日志，按级别和消息归组统计新增、消失及次数变化，并展开查看两侧原文和文件位置。
- 聚合异常关键词，快速定位错误和故障信息。
- 自动把 Python Traceback 和常见 Java 异常堆栈合并为一条多行事件，保留首行、末行和每一条原始行号。
- 在多行事件视图中折叠或展开完整堆栈，按异常摘要筛选并查看每次出现次数；搜索堆栈内部函数名会返回所属事件。
- 将搜索结果导出，并在浏览器中保留最近打开记录。
- 本地 HTTP 服务仅供本机工作台使用，日志不需要上传到远程服务。

## 安装

需要安装 Rust 工具链。克隆仓库后，在仓库根目录执行：

```sh
cargo install --path .
```

也可以构建可执行文件：

```sh
cargo build --release
```

构建产物位于 `target/release/logloom`。可将该目录加入 `PATH`，或直接运行该文件。

首次试用可直接用 Cargo 构建并打开一份已有日志：

```sh
cargo run --release -- ./app.log
```

命令会启动本机网页工作台并打开浏览器；也可以安装后使用 `logloom ./app.log`。

## 使用

分析一个日志文件，自动启动本地工作台并在浏览器中打开：

```sh
logloom /var/log/app.log
```

也可以同时打开多个文件：

```sh
logloom /var/log/api.log /var/log/worker.log
```

Logloom 会尝试解析每行 JSON 对象中的时间、级别和消息，并保留其余字段供筛选。普通文本行也会作为日志记录显示和搜索。

### JSONL

JSONL 文件每行一个 JSON 对象，例如：

```jsonl
{"time":"2026-12-10T09:00:00Z","level":"info","msg":"服务启动","service":"api"}
{"time":"2026-12-10T09:00:02Z","level":"error","msg":"数据库连接失败","service":"api"}
```

直接打开文件即可使用 JSON 字段筛选：

```sh
logloom ./app.jsonl
```

### 标准输入与文件实时追踪

通过 `-` 从标准输入读取日志：

```sh
cat ./app.log | logloom -
```

也可以将其他程序的输出接入工作台：

```sh
docker logs -f my-service 2>&1 | logloom -
```

标准输入会按流式方式送入工作台。文件的实时追踪使用 `--follow`，启动时先载入已有内容，之后持续读取文件末尾新增的完整日志行：

```sh
logloom --follow ./app.log
```

可以一次追踪多个文件：

```sh
logloom --follow ./api.log ./worker.log
```

在另一终端向文件追加日志，工作台会自动载入新行，无需重新导入或刷新页面：

```sh
printf '%s\n' \
  '{"time":"2026-12-10T09:00:00Z","level":"info","msg":"服务已启动"}' \
  '{"time":"2026-12-10T09:00:02Z","level":"warn","msg":"请求耗时偏高"}' \
  '{"time":"2026-12-10T09:00:05Z","level":"error","msg":"数据库连接失败"}' \
  >> ./app.log
```

在工作台中按“暂停”可暂缓页面更新；追踪仍会接收并缓存新日志，页面会累计显示新增行数。点击“继续”后可查看缓存内容。启用“跟随最新”时，新日志到达后页面自动滚到最新位置；关闭后可留在当前位置回看。关键词、级别和来源筛选可与实时追踪同时使用。

### 收藏日志与查看排查线索

在普通日志列表或实时追踪中新日志行上选择“收藏”，可同时填写一条备注；之后可修改备注或取消收藏。每条线索会保存日志来源、行号、时间、原始内容及附近日志快照。打开工作台侧栏的“排查线索”，可按文件筛选或搜索文件名、日志内容和备注。线索可直接展开前后上下文、继续扩大范围，也可跳回完整日志中的原位置。

线索默认保存在启动命令所在目录的 `.logloom-bookmarks.json`。可通过 `LOGLOOM_BOOKMARKS` 指定其他持久化文件，工作台和 CLI 会读取同一份线索数据：

```sh
LOGLOOM_BOOKMARKS="$HOME/.local/share/logloom/bookmarks.json" logloom ./app.log
```

在终端查看全部线索，或按文件和关键词筛选：

```sh
logloom bookmarks
logloom bookmarks --file ./app.log --query 数据库
```

`logloom clues` 是 `logloom bookmarks` 的同义命令。CLI 输出来源、行号、日志时间、备注和收藏时保存的上下文。也可用 `--json` 获取结构化结果，或用 `--id './app.log::42'` 查看指定行的线索：

```sh
logloom bookmarks --json
logloom bookmarks --id './app.log::42'
```

用 `--store <文件>` 可为单次 CLI 查询指定书签文件；未指定时读取 `LOGLOOM_BOOKMARKS` 或当前目录的默认文件。

### 搜索与筛选

在工作台中输入关键词进行全文搜索，再组合时间范围、级别、来源和 JSON 字段条件。实时追踪时，筛选会应用于新到的日志。搜索结果中的“查看上下文”可显示目标行前后的原始日志，目标行会高亮；可逐步扩大前后范围，并跳回完整日志中的该行。异常关键词统计可直接用于快速筛选相关记录，当前结果也可导出。

使用“保存当前搜索”可将当前关键词、日志级别和适用文件保存为命名搜索。保存后可直接点击名称重新应用这些条件，也可重命名或删除预设。文件范围用于限制预设适用的日志来源。重启工作台后，这些预设仍会保留；点击预设会恢复筛选条件，命中结果仍可展开上下文或收藏日志。

在命令行列出已保存的搜索，或查看 JSON 格式结果：

```sh
logloom saved-searches list
logloom saved-searches list --json
```

按名称或 ID 执行预设。若预设指定了日志文件，命令会自动打开该文件；适用于所有文件的搜索可在命令后提供要搜索的日志文件：

```sh
logloom saved-searches run '数据库连接失败'
logloom saved-searches run '错误日志' ./app.log ./worker.log
```

例如，在 `./app.jsonl` 中筛选关键词 `数据库连接池` 和级别 `ERROR`，保存为“数据库连接池错误”后，重启工作台即可点击该名称恢复搜索；也可在终端运行 `logloom saved-searches run '数据库连接池错误'`。CLI 会输出匹配行及来源行号，可继续用 `logloom context --file ./app.jsonl --line 42` 查看前后文；要管理书签，可在工作台的“排查线索”页操作，或用 `logloom bookmarks` 查看已有书签。

已保存的搜索默认写入启动命令所在目录的 `.logloom-saved-searches.json`。设置 `LOGLOOM_SAVED_SEARCHES` 可让网页工作台和命令行共用其他存储文件，`--store <文件>` 可为单次 CLI 操作指定存储位置：

```sh
LOGLOOM_SAVED_SEARCHES="$HOME/.local/share/logloom/searches.json" logloom ./app.log
logloom saved-searches list --store ./searches.json
```

### 多行异常堆栈

打开包含异常的普通文本日志时，工作台会把连续的 Python Traceback 或常见 Java 异常行合并成一条事件。事件仍保留原始文件、首行号、末行号和每一行的原文，因此可以从事件直接跳回完整日志中的位置。普通日志行会按原顺序保留在事件之间，不会被吞掉。

识别的 Python 形式以 `Traceback (most recent call last):` 开头，包含 `File "...", line N, in ...` 和异常类型；Java 形式包含 `Exception`、`Error` 或 `Caused by:` 摘要，并收集后续 `at 包名.类.方法(文件:行号)`、`... N more` 等堆栈行。相邻的缩进行、`Caused by` 链和抛出摘要会留在同一事件中。

例如下面的日志会显示为三条事件（两条普通日志和一条异常事件），而不是把堆栈拆成多条结果：

```text
2026-12-10 09:00:00 INFO 服务启动
Traceback (most recent call last):
  File "worker.py", line 18, in run
    load_config()
  File "config.py", line 7, in load_config
    return open(path)
FileNotFoundError: [Errno 2] No such file or directory: 'app.toml'
2026-12-10 09:00:01 INFO 进程退出
```

在“异常摘要”栏点击 `FileNotFoundError`、`NullPointerException` 等摘要即可筛选所有同类事件，并查看出现次数。点击事件可展开完整堆栈，或打开“前后日志”查看事件前后仍按原始行号排列的内容。全文搜索堆栈中的函数名、类名或文件名时，命中结果会定位到所属事件，同时保留搜索词所在的原始行。

命令行的 `--check` 会加载并校验多行事件索引，适合在脚本或部署检查中确认事件边界；实际阅读和筛选请直接启动网页工作台：

```sh
logloom ./worker.log
logloom ./worker.log --no-open
logloom ./worker.log --check
```

也可直接在终端按异常摘要查看堆栈事件，并统计每类摘要的出现次数：

```sh
logloom stacktraces ./worker.log
logloom stacktraces ./app.log ./worker.log --summary 'ValueError: invalid input'
logloom stacktraces ./app.log --json
```

事件统计只针对当前载入的日志来源和筛选条件计算。启用 `--follow` 时，完整堆栈会在其末行到达后作为一条新事件加入列表；正在写入的未闭合堆栈会等待后续行，不会提前截断正文。

### 按请求编号查看完整轨迹

打开多份日志后，可集中查看同一个请求在不同文件中的记录。JSON 日志会从 `request_id`、`requestId`、`request-id`、`req_id`、`reqId`、`trace_id`、`traceId` 和 `trace-id` 字段提取编号，字段名不区分大小写。普通文本日志也支持这些常见键名，键和值之间可用 `=` 或 `:`，值可以不加引号、用单引号或双引号括起，例如 `request_id=req-42`、`requestId: req-42`、`trace_id='tr-7'`。日志分析页结果区的“按请求编号查看跨文件轨迹”面板支持输入编号；日志卡片中识别到的编号也可直接点击打开对应轨迹。轨迹保留来源文件、原始行号、级别和原始内容。点击事件可返回日志分析视图并定位原行、展开已有上下文。

可识别时间的事件按时间排列，并显示与上一条可识别时间事件的间隔。没有可识别时间的记录单独列出并标记“时间不可识别”，不会据此推断事件先后或服务调用关系。

下面的三个文件示例包含交错的不同请求。保存后，启动工作台，在结果区展开“按请求编号查看跨文件轨迹”并输入 `req-42`，或在命令行查询同一编号。只有 `req-42` 的记录会出现在轨迹中；事件保留各自文件和原始行号：

`api.jsonl`：

```jsonl
{"timestamp":"2026-12-10T09:00:00Z","level":"info","request_id":"req-42","msg":"收到请求"}
{"timestamp":"2026-12-10T09:00:00.300Z","level":"info","request_id":"req-99","msg":"收到另一请求"}
```

`worker.jsonl`：

```jsonl
{"timestamp":"2026-12-10T09:00:01Z","level":"info","trace_id":"req-42","msg":"开始处理任务"}
```

`database.jsonl`：

```jsonl
{"timestamp":"2026-12-10T09:00:02Z","level":"info","request_id":"req-42","msg":"查询完成"}
```

```sh
logloom ./api.jsonl ./worker.jsonl ./database.jsonl
logloom request-trail req-42 ./api.jsonl ./worker.jsonl ./database.jsonl
```

CLI 也接受 `trail` 和 `请求轨迹` 命令名，并可用 `--json` 输出结构化事件和行号：

```sh
logloom trail req-42 ./api.jsonl ./worker.jsonl ./database.jsonl --json
```

对于不符合上述常见键值形式的文本日志，可用 `--pattern` 指定提取编号的正则表达式。有捕获组时以第一个捕获组作为编号；没有捕获组时使用整个匹配内容。帮助中可查看完整参数说明：

```sh
logloom request-trail --help
logloom request-trail trace-17 ./api.log ./worker.log --pattern 'trace[=: ]+([A-Za-z0-9-]+)'
```

例如，文本行 `2026-12-10T09:00:03Z INFO trace=trace-17 任务完成` 会按上述规则提取 `trace-17`。

### 查看指定日志行的前后上下文

命令行可按日志文件和行号直接查看一条记录前后的原始日志。`--before` 和 `--after` 分别指定目标行之前和之后要显示的行数，行号使用文件中的原始行号；输出包含文件名、行号和原文，并用 `>` 标记目标行：

```sh
logloom context --file ./app.log --line 42 --before 10 --after 10
```

网页中的搜索结果、异常峰值和排查线索也可直接打开对应行的上下文。上下文视图会高亮目标行，可继续扩大查看范围，也可返回完整日志列表并定位到原行。

### 按级别查看数量与异常峰值

工作台会按当前选中的日志来源和时间范围统计 DEBUG、INFO、WARN、ERROR 等级的日志数量。点击某个级别的统计卡片，可将该级别应用到日志筛选并查看匹配行；点击时间峰值区间，则会筛选对应时段并定位异常行。异常峰值行可直接查看前后上下文、高亮目标行、逐步扩大查看范围，并跳回完整日志位置。统计与日志列表使用相同的来源和时间条件，便于从汇总直接回到原始记录。

使用 `--follow` 实时追踪文件时，新增日志会进入当前筛选结果，级别数量和时间峰值也会随之更新。可以先选择文件、时间范围和级别，再持续观察异常级别是否突然增多。

命令行可用 `--level`（或 `--级别`）按级别筛选原始日志行，级别名称不区分大小写。使用 `--level-stats`（或 `--级别统计`）可汇总输入文件或指定时间范围内的各级别数量和异常时间峰值。单独使用统计选项时，打印统计后退出；与级别或时间筛选组合时，先打印统计，再输出筛选命中的原始日志行：

```sh
logloom --level ERROR ./app.jsonl
logloom --level WARN --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' ./app.jsonl
logloom --level-stats ./app.jsonl
logloom --级别统计 --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' ./app.jsonl
logloom --level-stats --level ERROR ./app.jsonl
```

下面的 JSONL 示例可用于验证级别筛选和统计。级别筛选结果保留文件名、原始行号及原始日志内容；统计结果会列出各级别数量和异常峰值对应的时间段。与级别筛选同时使用时，统计仍按当前来源和时间范围汇总，随后只输出指定级别的日志：

```jsonl
{"time":"2026-12-10T09:00:00Z","level":"DEBUG","msg":"开始请求","service":"api"}
{"time":"2026-12-10T09:00:01Z","level":"INFO","msg":"请求已接收","service":"api"}
{"time":"2026-12-10T09:00:02Z","level":"WARN","msg":"请求耗时偏高","service":"api"}
{"time":"2026-12-10T09:00:03Z","level":"ERROR","msg":"数据库连接失败","service":"api"}
```

将上例保存为 `./app.jsonl` 后，运行上面的命令即可查看筛选和统计结果。

### 按时间筛选与定位异常时段

命令行可按起始时间、结束时间或两者同时筛选带时间戳的日志。时间可写为 `YYYY-MM-DD`、ISO 8601 时间（可带 `Z` 或时区偏移）或 Unix 时间戳；不带可识别时间戳的普通文本行不会匹配时间筛选。筛选结果按原始日志行输出：

```sh
logloom --起始时间 '2026-12-10T09:00:00Z' --结束时间 '2026-12-10T09:05:00Z' ./app.jsonl
```

英文别名 `--from` 和 `--to` 也可使用；单独指定一侧时，另一侧不设边界。支持多个输入文件，也支持从标准输入读取：

```sh
logloom --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' ./api.log ./worker.log
cat ./app.log | logloom - --结束时间 '2026-12-10T09:05:00Z'
```

在网页工作台的筛选区中，时间分布概览按时间区间展示日志量并标出异常集中的区间。系统会根据日志跨度自动选择合适的分钟或小时粒度，页面同时显示当前范围内各日志级别的数量，红色部分表示错误及其他异常级别。点击异常区间后，工作台会筛选该时段的真实日志、定位首条异常，并展开其前后各 5 行上下文。也可在筛选栏中直接输入时间范围，或与关键词、级别、来源及 JSON 字段条件组合使用；清除时间范围后，关键词和级别条件会继续保留。

没有可识别时间戳的日志会在时间分布区域单独显示数量，并提供“查看未标记时间日志”入口。这些记录仍保留在搜索结果中，可以继续使用关键词、级别和来源筛选，不会被时间图表丢弃。

下面的示例包含一个明显的错误高峰。将内容保存为 `./峰值示例.jsonl` 后运行工作台，先点击错误集中的柱状区间，再输入 `数据库` 并选择 `ERROR`，即可核对组合筛选结果。点击“清除时间范围”后，数据库关键词和 `ERROR` 级别仍然有效：

```jsonl
{"time":"2026-12-10T09:00:00Z","level":"INFO","msg":"服务启动"}
{"time":"2026-12-10T09:01:00Z","level":"INFO","msg":"收到请求"}
{"time":"2026-12-10T09:05:00Z","level":"ERROR","msg":"数据库连接失败"}
{"time":"2026-12-10T09:05:10Z","level":"ERROR","msg":"数据库连接失败"}
{"time":"2026-12-10T09:05:20Z","level":"ERROR","msg":"数据库连接失败"}
{"time":"2026-12-10T09:06:00Z","level":"WARN","msg":"请求重试"}
{"level":"INFO","msg":"没有时间字段的旧格式日志"}
```

```sh
logloom ./峰值示例.jsonl
```

### 两份日志对比

命令行和网页工作台都支持比较两份实际日志。系统按日志级别和消息模式归组，比较两侧出现次数并标记新增、消失、增多、减少或未变化。每组都保留两侧原始日志行和文件位置，便于从统计结果回查现场。

默认启用动态字段归一化，只归一化 ISO 日期/时间、`HH:MM:SS` 时间，以及 `request_id`、`req_id`、`trace_id`、`correlation_id`、`span_id` 等常见编号字段的值，其他数字保留。归组会忽略大小写和多余空白。网页中可取消“归一化常见时间戳和请求编号”后重新比较；CLI 可使用 `--no-normalize` 关闭。页面会显示当前采用的归组规则。

#### 命令行比较

使用 `compare` 命令传入基准日志和对比日志。`diff`、`日志对比` 和 `比较` 是同义命令：

```sh
logloom compare ./部署前.log ./部署后.log
logloom compare ./部署前.log ./部署后.log --no-normalize
```

结果按新增、消失、增多、减少和未变化归组，并给出两侧数量、文件位置及对应原文。新增表示只出现在对比日志，消失表示只出现在基准日志；增多和减少表示消息模式在两侧都出现，但次数有所变化。需要脚本处理时添加 `--json`：

```sh
logloom diff ./部署前.log ./部署后.log --json
```

比较结果保留两侧原始行号，可用 `context` 命令展开附近日志：

```sh
logloom context --file ./部署后.log --line 42 --before 5 --after 5
```

如果文件不存在或两侧参数缺失，命令会打印简体中文错误并返回失败状态。

#### 网页工作台

在侧栏或页面顶部打开“日志对比”页，分别选择基准日志和对比日志。两个来源下拉框可选择工作台已载入的日志，也可分别点击“导入本地文件”读取本机日志。若要先在命令行载入多份日志，可运行：

```sh
logloom ./正常运行.log ./故障运行.log
```

点击“开始对比”后，可按变化类型和日志级别筛选结果。勾选或取消动态字段归一化后重新比较，可检查具体时间戳或请求编号是否导致差异。展开结果可查看两侧原文、文件名、行号及前后上下文，也可跳回日志分析页搜索对应消息。点击“导出 Markdown”会将当前筛选结果及两侧数量、原文和位置导出为排查清单。

### 无浏览器模式与检查

使用 `--no-open` 启动服务但不自动打开浏览器。`--check` 用于加载和检查日志后退出，适合脚本或冒烟验证：

```sh
logloom ./app.jsonl --no-open --check
```

从仓库源码直接运行工作台：

```sh
cargo run -- ./app.log
```

## 开发与验证

```sh
cargo fmt --check
cargo test
cargo clippy -- -D warnings
```

CI 会执行格式检查、编译和临时日志文件端到端冒烟验证。
