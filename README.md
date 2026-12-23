# Logloom

## 项目简介

Logloom 是一个在本机运行的日志排查工具，支持普通文本和 JSONL。用 `logloom follow` 可以在终端实时跟随新增日志，按级别和关键词筛选，并用颜色区分级别。也可在网页工作台搜索日志、查看上下文和追踪请求，或在命令行比较发布前后的错误。日志在本机读取和处理，查询结果保留来源和原始行号。

| 你要回答的问题 | 从哪里开始 |
| --- | --- |
| 怎样实时查看新增的错误日志？ | [跟随日志并按级别筛选](#实时查看与实时筛选) |
| 发布后的错误相较发布前有什么变化？ | [`error-log-compare`：比较两份日志](#发布前后错误日志对比) |
| 同一批日志中，两个时间段的错误有什么变化？ | [`error-window-compare`：比较两个时间窗口](#错误日志时间段比较) |
| 固定时间桶中各级别日志有多少，错误高峰在哪里？ | [`time-bucket-summary`：时间桶摘要](#时间桶摘要) |
| 一份或多份日志中有哪些重复错误？ | [`error-clusters` 归并重复异常](#错误分组摘要) |
| 哪些分钟或五分钟窗口出现了错误高峰？ | [`peaks`：统计错误高峰](#错误高峰) |
| 某条错误或某个请求究竟发生了什么？ | [`trace`、`context`：请求、堆栈和上下文排查](#请求堆栈和上下文排查) |

## 亮点

- 在终端或网页实时跟随新增日志，按级别和关键词筛选。网页工作台也可持续读取标准输入。
- 按关键词、级别、来源、时间范围和 JSON 字段组合筛选日志。
- 查看级别统计、时间分布、错误分组和异常堆栈。
- 离线比较发布前后的错误组，区分新增、消失、次数增加、次数减少和未变化，并保留两侧来源行号。
- 按时间窗口生成事件时间线，支持筛选、收藏线索以及 Markdown 或 JSON 导出。
- 按包含边界的起止时间汇总多份日志，按时间排序并为窗口内记录补充来源内前后文，可导出 Markdown。
- 按固定时间桶汇总各日志级别数量，并定位错误记录数最高的时间桶。
- 按完整错误消息精确排行，保留消息中的数字等动态内容，并可跳转查看原始上下文。
- 按 1 分钟或 5 分钟窗口统计错误高峰，支持时间范围筛选，并显示代表日志、来源行号和上下文入口。
- 展开命中行的前后文，并保留来源文件和原始行号。
- 通过 `request_id` 或 `trace_id` 串联跨文件请求轨迹。
- 比较两次运行的日志，收藏命中线索、添加备注并导出 JSON，也可保存常用搜索。
- 导出带上下文的 Markdown 诊断报告，或导出 JSONL 和 CSV 数据。

## 安装

从源码安装需要 Rust 和 Cargo。尚未安装时，可使用 rustup 配置工具链。[rustup 安装指南](https://rustup.rs/)

```sh
git clone https://github.com/zhyzx35607/logloom.git
cd logloom
cargo install --path . --locked
```

### 一键运行示例

构建并查询仓库中的合成日志，查看 `CTX_MATCH` 命中行及其前后各一行。输出会保留来源文件和原始行号，命中行以 `>` 标记。相邻命中的重叠上下文只输出一次，窗口不会跨越文件边界。将查询词改为 `CTX_NO_MATCH` 可验证无匹配时的输出。完整样例说明见 [examples/context_search/README.md](examples/context_search/README.md)。

```sh
cargo run -- \
  --query CTX_MATCH \
  --before-context 1 --after-context 1 \
  examples/context_search/api.log examples/context_search/worker.log
```

### 试用终端实时跟随

安装后，在仓库根目录复制运行下面的命令。脚本会把样例日志复制到临时目录，启动跟随后写入新的日志，验证结束后清理临时目录。[样例日志](examples/live_follow/app.log)

```sh
bash scripts/smoke_live_follow.sh "$(command -v logloom)"
```

示例用 `--level ERROR --query timeout` 筛选新增日志，用 `--color always` 显示颜色。追加的 `WARN` 行和不含 `timeout` 的 `ERROR` 行会被筛掉。唯一匹配的新增记录在第 6 行，日志原文会以红色显示。

```text
/tmp/…/app.log:6: 2026-12-22T09:00:05Z ERROR inventory timeout during live follow
```

用自己的日志时，可以直接运行下面的命令。看到“实时跟随已启动”后，终端会陆续显示匹配的新增完整行。按 `Ctrl-C` 停止。

```sh
logloom follow ./app.log --level ERROR --query timeout
```

### 打开网页并查询日志

以下命令启动网页工作台并尝试打开浏览器。也可以复制终端打印的本机地址访问。

```sh
logloom ./app.log
```

安装 Python 3 后，可以在仓库根目录运行以下命令，用临时目录里的合成日志验证命令行查询。

```sh
cargo build --locked
python3 scripts/smoke_log_query_recovery.py target/debug/logloom
```

验证通过后，可对自己的日志执行关键词查询；结果会显示来源路径、原始行号和完整原始记录：

```sh
target/debug/logloom ./app.log --query '数据库 连接失败'
```

要在终端查看文件中已有的日志，可以按级别或时间范围查询。

```sh
logloom --level ERROR ./app.log
```

也可以直接按关键词查询。关键词按空格拆分，所有词都必须匹配；输出保留来源路径、原始行号和完整原始记录：

```sh
logloom ./app.log --query '数据库 连接失败' --before-context 2 --after-context 2
logloom --query timeout --level ERROR ./app.log
cat ./app.log | logloom - --query '连接超时'
```

第一条命令会显示每条关键词命中记录及同一来源前后各两行；命中行以 `>` 标记。

若没有结果，先确认输入路径正确，再检查查询词（多个词必须同时出现在记录中）和级别等筛选条件；可暂时移除筛选或缩短查询词。若 CLI 报告无法读取输入，请检查路径和文件权限。`logloom --check ./app.log` 可载入并验证索引、搜索、筛选和堆栈事件；它不会修复或改写日志。

要快速比较两次运行中的错误，可在仓库根目录运行自带样例，无需准备自己的日志，也不会启动网页服务：

```sh
cargo run -- compare examples/log_compare/before.log examples/log_compare/after.log --level error
```

样例会显示 `QueueError` 为新增、`LegacyInventoryError` 为移除，以及数据库和支付错误组在两次运行中持续存在。时间戳和 `request_id` 等动态值默认会归一化，因此请求编号不同的同一错误仍可匹配。需要查看更完整的错误计数、来源行号和 JSON 报告时，可继续参考[发布前后错误日志对比](#发布前后错误日志对比)。首次构建可能需要下载依赖，后续运行对比不需要网络。

查看多份日志中的重复异常时，可使用 `error-clusters`。下列样例共 5 组、16 条错误日志，出现最多的是数据库连接池错误，共 12 次。[错误分组摘要](#错误分组摘要)

```sh
./target/release/logloom error-clusters \
  examples/error_groups/api.jsonl examples/error_groups/worker.jsonl
```

若要打开网页工作台，可继续运行以下命令；程序会载入三个样例日志并在终端打印本机访问地址：

```sh
./target/release/logloom examples/request_timeline/gateway.jsonl examples/request_timeline/orders.log examples/request_timeline/payments.jsonl
```

常用启动方式

```sh
# 启动服务但不自动打开浏览器
logloom ./app.log --no-open

# 一次载入多个来源
logloom ./api.log ./worker.jsonl

# 从标准输入载入日志
cat ./app.log | logloom -
docker logs -f my-service 2>&1 | logloom -

# 打开网页工作台并自动开始实时追踪
logloom --follow ./app.log ./worker.log

# 载入并验证索引、搜索、筛选和堆栈事件，然后退出
logloom --check ./app.log
```

工作台默认通过本机回环地址提供服务。

## 日志输入与识别规则

每个输入文件按行读取。文件路径会作为来源名称，行号从 1 开始。标准输入的来源名称为 `stdin`。多文件结果保持输入文件顺序和文件内原始顺序。

### JSONL

每行是一个 JSON 对象时，Logloom 将它作为一条结构化记录。对象中的嵌套值会递归展开为点号路径，例如 `request.id`。数组和标量值会保留为字段值。

例如，以下 JSONL 文件包含两条记录，每行各一个 JSON 对象：

```jsonl
{"timestamp":"2026-12-16T09:00:00Z","level":"INFO","service":"api","request_id":"req-42","message":"开始处理订单"}
{"timestamp":"2026-12-16T09:00:01Z","level":"ERROR","service":"api","request_id":"req-42","message":"数据库连接超时"}
```

### key=value 普通文本

常见的键值日志也可以直接载入。Logloom 会尝试提取行内的 `key=value` 字段；值可不加引号，也可用单引号或双引号括起（带空格的值需要加引号）。例如：

```text
2026-12-16T09:00:01Z level=ERROR service=api request_id=req-42 detail="数据库连接超时"
```

这类行仍会作为普通文本保留原文，同时可将 `level`、`service`、`request_id`、`detail` 等键值作为字段筛选、统计和导出。Logloom 也会尝试从常见时间字段或行内时间识别时间，并从 `level` 等字段或文本中识别级别。请求轨迹命令同样支持文本中的 `request_id=`、`trace_id=` 等常见标识写法。

识别字段使用以下候选名称，匹配时不区分大小写

| 记录属性 | 候选字段 |
| --- | --- |
| 时间 | `timestamp`、`@timestamp`、`time`、`ts` |
| 级别 | `level`、`severity`、`lvl` |
| 消息 | `message`、`msg`、`log`、`error` |

时间可以是日期、ISO 8601 时间或 Unix 时间戳。未识别到时间的记录仍会载入，但在时间范围筛选中不会命中，也不会进入时间桶。未识别到消息字段时使用整行 JSON 作为消息。

### 普通文本

非 JSON 行也会作为日志记录保存。Logloom 会启发式识别以下级别

`TRACE`、`DEBUG`、`INFO`、`WARN`、`WARNING`、`ERROR`、`FATAL`、`CRITICAL`

级别词需要出现在单词边界中，使用一行中最先出现的级别。时间识别会尝试常见的日期加时间写法和单独的时间戳。其他文本会保留为原始内容和消息，且可通过全文搜索查询。

## 工作台筛选与导航

网页结果区支持以下筛选

- 关键词搜索同时检查原始日志和解析后的消息。关键词按空格拆分，所有词都需要出现，匹配不区分大小写。
- 级别筛选不区分大小写。
- 字段筛选要求字段存在；字段可以来自 JSON 对象（嵌套字段使用点号路径）或普通文本中的 `key=value`，可继续按字段值做不区分大小写的包含匹配。
- 来源筛选按来源名称精确匹配。
- “开始时间”和“结束时间”按浏览器本地时区填写，查询和下载时会转换为 UTC。两端可分别设置，均包含边界。结束时间只填到分钟时，边界为该分钟的第 `59.999` 秒。设置任一边界后，仅匹配时间戳可解析的记录。

### 按字段筛选并导出

启动工作台后，在结果区的“字段”和“字段值”框中输入条件即可查看匹配记录。字段名可使用 JSON 对象中的字段（嵌套字段用点号路径，例如 `request.id`），也可使用普通文本日志中识别出的 `key=value` 字段。只填写字段名时会筛选包含该字段的记录；再填写字段值时，会按不区分大小写的包含匹配筛选字段值。例如，字段填 `service`、字段值填 `payments`，可匹配 `service` 值中包含 `payments` 的日志。

如需直接打开网页查看日志，可运行以下命令；默认会尝试打开浏览器，使用 `--no-open` 时可复制终端打印的本机访问地址：

```sh
logloom ./app.jsonl --no-open
```

网页关键词上下文操作示例：用自己的日志路径替换 `./api.log`，启动工作台后在“搜索日志内容”框输入 `数据库 连接失败`，再点击命中结果上的“查看前后文”展开原始上下文。

```sh
logloom ./api.log
```

关键词按空格拆分，两个词都需出现在记录中；展开后，网页会在当前命中行旁标注“匹配结果”，前后行仅作邻近上下文，不一定符合关键词条件。`>` 是 CLI 输出中的命中行标记，不是网页标记。

CLI 也可以按字段和值筛选，并将全部匹配记录导出为 JSONL 或 CSV：

```sh
logloom export ./app.jsonl --format jsonl --output ./payments.jsonl --field service --value payments
logloom export ./app.jsonl --format csv --output ./request.csv --field request.id --value req-42
```

网页中的 JSONL、CSV 下载按钮以及 CLI 导出都会应用当前指定的筛选条件；网页导出包含全部命中记录，不限于当前分页。JSONL 每行是一条完整记录，包含 `id`、`source`、`line_number`、时间、级别、消息、原始日志和解析字段；CSV 使用对应列标题，`fields` 列以 JSON 保存解析字段，并按 CSV 规则转义逗号、引号和换行。

点击结果可以查看同一来源的原始行及前后文。实时跟随时可以暂停页面更新，工作台仍会接收并缓存新日志，恢复后可以继续查看新增记录。

工作台还提供以下排查页面和入口

- 级别统计和时间分布。无法解析时间的记录会单独统计。
- 字段值分布。在字段筛选框中输入字段名后，可查看该字段不同值的日志数量；统计按当前来源和时间范围筛选，不受关键词、级别和字段值筛选影响。点击某个值会将其填入字段值筛选并立即查询。
- 错误日志分组。`ERROR`、`FATAL` 和 `CRITICAL` 会按规范化消息聚合，并显示次数和首次出现位置。
- 异常堆栈。常见 Python Traceback 和 Java 多行堆栈会作为完整事件呈现。
- 请求时间线。可查询当前已载入来源中的跨文件记录；也可从 JSON 请求标识打开请求上下文。
- 事件时间线。可按时间窗口、级别、关键词和起止时间筛选事件，结合实时跟随观察新增日志。
- 日志对比。可以比较两次运行，查看新增、消失、增多、减少和未变化的消息组。
- 书签和已保存搜索。书签可以附加备注，搜索条件可以在重启后恢复。
- 下载和诊断导出。网页导出使用当前筛选条件，并包含全部匹配记录，不受当前分页影响。

手动查询请求时间线时，默认按编号精确匹配 JSON 中的 `request_id`、`trace_id` 字段，以及普通文本中明确标注的 `request_id=`、`trace_id=` 等键值；可以指定标识类型或使用正则提取。相似值例如 `demo-order-101` 和 `demo-order-1010` 会分别处理，JSON 消息正文中偶然出现的编号不会自动关联。请求上下文视图则只查找 JSON 对象中类型和值都相同的 `request_id` 或 `trace_id` 字段，不会把纯文本键值行或另一种标识类型混入。

### 通过时间轴定位异常高峰

普通启动网页工作台即可使用“日志时间轴”，不需要额外的子命令或启动选项。

- 粒度可选“自动”“分钟”“小时”；自动模式在可识别时间跨度不超过 6 小时（含）时使用分钟，否则使用小时。柱高表示日志量，红色部分表示异常日志量。
- 时间轴按当前关键词、级别、来源和字段条件统计，不随开始、结束时间筛选缩短，因此选中时段后仍可切换到其他高峰。时间桶按 UTC 分钟或小时边界对齐，采用左闭右开区间，并保留首末时间桶之间的空桶。
- 点击有日志的时间柱，会保留关键词、级别、来源及字段筛选，切换到对应时段的结果，并定位、展开该桶首条异常的原始上下文；没有异常时定位首条日志。可以直接点击另一根时间柱切换时段。
- 点击“清除时间范围”会恢复选中时间柱前的起止时间，不会清空其他筛选；若此前未设起止时间，则回到原来的全部时间范围。
- 缺失或无法解析时间戳的记录不会被塞入任何时间桶，而会单独计数。点击“查看未识别时间戳”可查看这些原始记录，再次点击可退出；该入口保留其他筛选，但不应用起止时间。

也可以点击“级别统计与异常峰值”中的“时间段峰值”卡片，跳转到对应时段和主要级别的原始日志。

在仓库根目录可复制运行以下样例。它包含两个异常高峰、一条正常日志，以及两条没有可解析时间戳的记录：

```sh
demo_file="$(mktemp "${TMPDIR:-/tmp}/logloom-time-spike.XXXXXX")"
cat > "$demo_file" <<'EOF'
{"timestamp":"2026-12-14T10:00:01Z","level":"ERROR","message":"demo-spike database failure one"}
{"timestamp":"2026-12-14T10:00:05Z","level":"ERROR","message":"demo-spike database failure two"}
{"timestamp":"2026-12-14T10:00:59.999999999Z","level":"ERROR","message":"demo-spike database failure three"}
{"timestamp":"2026-12-14T10:01:00Z","level":"INFO","message":"demo-spike recovery started"}
{"timestamp":"2026-12-14T10:03:01Z","level":"ERROR","message":"demo-spike upstream timeout one"}
{"timestamp":"2026-12-14T10:03:05Z","level":"ERROR","message":"demo-spike upstream timeout two"}
{"timestamp":"not-a-timestamp","level":"INFO","message":"invalid timestamp row"}
{"level":"INFO","message":"missing timestamp row"}
EOF
cargo run --release -- "$demo_file" --no-open
rm -f "$demo_file"
```

打开终端打印的本机地址，将时间轴粒度设为“分钟”，搜索 `demo-spike`，应有 6 条结果。依次点击包含 3 条和 2 条异常的时间柱，结果应分别收窄到 3 条和 2 条，关键词保持不变；点击“清除时间范围”后恢复为 6 条。第一个高峰应包含 `10:00:59.999999999Z` 的异常，但不包含恰在下一桶起点 `10:01:00Z` 的正常日志。清空关键词，再点击“查看未识别时间戳”，可看到两条未参与分桶的记录。时间桶按 UTC 对齐，界面时间标签按浏览器本地时区显示。完成后按 `Ctrl-C` 停止服务，最后一行会删除临时样例文件。

## 实时查看与实时筛选

### 在终端跟随新增日志

`logloom follow`（中文别名为 `logloom 实时跟随`）可以同时跟随多个日志文件。命令从启动时最后一个完整行之后读取，等新增日志写入换行符后再筛选和输出。所有文件共用一组筛选条件。级别按指定值匹配，关键词按空白分词后须全部匹配，两种筛选都忽略大小写。

```sh
# 只显示包含 timeout 的 ERROR 日志
logloom follow ./app.log --query timeout --level ERROR

# 同时跟随多个文件，使用中文命令和选项别名
logloom 实时跟随 ./app.log ./worker.log --关键词 数据库 --级别 WARN

# 用可重复的 --file 指定文件，以纯文本显示
logloom follow --file ./app.log --file ./worker.log --color never
```

每条记录按 `路径:行号: 原文` 显示。默认在终端按级别高亮原文，例如 `INFO` 用绿色、`WARN` 用黄色、`ERROR` 用红色。级别未知时使用默认样式。按 `Ctrl-C` 停止跟随，整个过程只读取日志文件。[颜色模式与参数](#实时跟随子命令用法)

### 在网页中实时追踪

运行 `logloom --follow ./app.log` 后，网页会自动开始实时追踪。如果通过 `logloom ./app.log` 打开工作台，可以点击“开始实时追踪”。在“级别”中选择 `ERROR`，在搜索框输入 `timeout` 并按回车，可持续查看匹配的错误。来源、时间范围和结构化字段筛选也会应用到新增记录。结果会用颜色标记级别，并高亮消息中命中的关键词。

```sh
# 同时跟随多个文件，手动打开终端打印的本机地址
logloom --follow --no-open ./app.log ./worker.log

# 持续接收容器日志，来源名称为 stdin
docker logs -f my-service 2>&1 | logloom --follow -
```

结果区最多保留最近 200 条记录。点击“暂停”可暂缓页面更新，期间匹配的新日志会被缓存。点击“继续”会显示缓存的记录。勾选“跟随最新”后，列表会自动滚动到最新结果。

工作台启动时会载入已有日志，随后约每 400 毫秒检查文件中新增的完整行。检测到文件被截断时会从头读取。开启实时追踪后，网页约每 1.2 秒通过 `/api/tail` 查询新增记录。

## CLI 参数速查

### 普通启动和筛选

```text
logloom <文件...> [选项]
logloom - [选项]
```

| 参数 | 作用 |
| --- | --- |
| `-q`、`--query`、`--关键词 <关键词>` | 按日志内容全文查询；空格分隔的多个词都必须匹配 |
| `--level <级别>` | 按级别筛选并打印命中的原始日志行，匹配不区分大小写 |
| `--from <时间>` | 只保留此时间及之后的记录 |
| `--to <时间>` | 只保留此时间及之前的记录 |
| `--level-stats` | 输出级别数量和可识别时间范围内的峰值 |
| `--before-context <N>`（兼容 `--context-before`） | 每条命中记录前显示同一来源的 `N` 条记录；非负整数，默认 `0` |
| `--after-context <N>`（兼容 `--context-after`） | 每条命中记录后显示同一来源的 `N` 条记录；非负整数，默认 `0` |
| `--follow` | 打开网页工作台后自动开始实时追踪 |
| `--no-open` | 启动工作台但不自动打开浏览器 |
| `--check` | 载入并验证后退出 |

### 上下文参数说明

各命令的上下文参数名称和默认行数如下。普通启动筛选的上下文参数需要和 `--query`、`--level`、`--from` 或 `--to` 至少一个筛选条件一起使用。

| 场景 | 参数 | 默认值（前 / 后） | 适用范围 |
| --- | --- | --- | --- |
| 普通启动筛选 | `--before-context N`（兼容 `--context-before`）；`--after-context N`（兼容 `--context-after`） | `0 / 0` | 为筛选命中行补充上下文，只从命中行所属来源读取 |
| [`error-context` / `error-context-export`](#错误上下文子命令用法) | `--before N`；`--after N` | `3 / 3` | 仅处理 `ERROR`、`FATAL` 和 `CRITICAL` 日志 |
| [`context`](#请求堆栈和上下文排查) | `--before N`；`--after N` | `10 / 10` | 查看指定文件和行号的邻近原始日志 |
| [`time-window-context`](#时间窗口上下文子命令用法) | `--before N`；`--after N` | `5 / 5` | 为时间范围内的记录补充同一来源的前后文 |
| [`diagnostic-export`](#markdown-诊断报告) | `--before N`；`--after N` | `3 / 3` | 将筛选命中和前后文写入 Markdown 诊断报告 |

`--from` 和 `--to` 可分别使用，支持 `YYYY-MM-DD`、ISO 8601 时间和 Unix 时间戳。未注明时区的日期和时间按 UTC 解释。`--to` 只填日期时覆盖当天，只填到分钟时覆盖该分钟。设置任一边界后，仅匹配时间戳可解析的记录。

上下文参数需要与 `--query`、`--level`、`--from` 或 `--to` 至少一个筛选条件一起使用。命中行在带上下文的输出中以 `>` 标记。

从仓库根目录运行以下命令，可直接用仓库内的样例日志筛选并显示命中行前后文：

```sh
cargo run -- --query 'Database 10003' --before-context 1 --after-context 1 examples/error_groups/api.jsonl
```

也可将 `cargo run --` 替换为已构建的 `target/debug/logloom`。`--query` 支持 `-q` 和 `--关键词`；查询中的多个空格分隔词都必须出现在记录中。筛选条件可组合使用，前后文只从命中行所属来源读取。

其他常见筛选示例：

```sh
logloom --level ERROR ./app.jsonl
logloom --level-stats ./app.jsonl
logloom --from '2026-12-10T09:00:00Z' --to '2026-12-10T09:05:00Z' ./app.jsonl
logloom --level ERROR --before-context 2 --after-context 3 ./app.jsonl
```

### 其他子命令

| 命令 | 用途 |
| --- | --- |
| `follow`、`实时跟随` | 在终端跟随文件新增日志，支持关键词筛选、级别筛选和颜色高亮 |
| `error-context`、`错误上下文`、`error-context-export`、`错误上下文导出` | 查看错误日志及其前后原文，可按关键词筛选并导出 |
| `error-events`、`错误事件` | 将 Python、Java 堆栈和单行错误统一为可筛选事件 |
| `stacktraces` | 查看或以 JSON 汇总 Python 和 Java 异常堆栈 |
| `compare` | 比较两次运行的日志，可用 `--level` 选择级别，并使用 `--no-normalize` 或 `--json` |
| `error-log-compare` | 对比发布前后两份错误日志，显示时间范围、记录数、分组变化、原始样例及未识别级别记录数 |
| `time-window-context` | 按包含边界的起止时间汇总多份日志，按时间排序并导出含前后文的 Markdown |
| `time-bucket-summary` | 按 UTC 固定时间桶汇总各级别记录数，并显示错误峰值 |
| `peaks` | 按 1 分钟或 5 分钟窗口统计错误高峰，支持时间范围筛选，并显示错误计数、代表日志和来源位置 |
| `request` | 按字段和值精确查找跨文件请求记录，也支持递归读取目录 |
| `json-filter`、`JSON筛选` | 按 JSON 字段路径和值筛选，显示原始行号和日志内容 |
| `request-trail` | 汇总多个来源中的请求轨迹，可指定 `--kind`、`--field`、`--pattern` 和 `--json` |
| `error-timeline` | 按时间窗口汇总错误日志，并保留原始记录位置 |
| `error-message-rank`、`错误消息排行` | 按完整错误消息精确统计错误次数，并保留原始记录位置 |
| `error-trend`、`错误趋势` | 按时间窗口统计错误数量变化，并排行常见错误消息 |
| `event-timeline` | 按时间窗口整理和筛选事件，导出 Markdown 或 JSON 时间线 |
| `context` | 按来源文件和行号查看前后文 |
| `diagnostic-export` | 生成带上下文的 Markdown 诊断报告 |
| `export` | 按筛选条件生成 JSONL 或 CSV |
| `error-clusters`、`错误归并` | 归并多份日志的重复异常，显示出现次数、首次及最近出现的时间和原始位置 |
| `error-summary` | 按规范化错误消息汇总多份日志，并输出 JSON、Markdown 或 HTML 报告 |
| `saved-searches` | 列出或执行已保存搜索 |
| `bookmarks` | 查询已保存的排查线索 |

所有子命令都支持 `--help`。命令也提供少量中文别名，例如 `实时跟随`、`错误上下文`、`错误上下文导出`、`错误趋势`、`错误摘要`、`请求轨迹`、`上下文`、`导出诊断` 和 `日志导出`。

### 错误上下文子命令用法

`error-context`（中文别名：`错误上下文`）与 `error-context-export`（中文别名：`错误上下文导出`）行为相同。两个命令会在一个或多个日志文件中查找错误记录，并显示每条命中记录前后的原始日志行。输出保留来源和原始行号；命中行以 `>` 标记。

```text
logloom error-context <日志文件...> [--before N] [--after N] [--query TEXT] [--output <路径>]
logloom error-context-export <日志文件...> [--before N] [--after N] [--query TEXT] [--output <路径>]
```

| 参数 | 作用 |
| --- | --- |
| `<日志文件...>` | 必填；一个或多个普通文本或 JSONL 日志文件 |
| `--before N` | 每条命中记录前显示同一来源的 `N` 条日志 |
| `--after N` | 每条命中记录后显示同一来源的 `N` 条日志 |
| `--query TEXT` | 只保留包含指定文本的错误记录 |
| `--output PATH`、`-o PATH`、`--输出 PATH` | 将纯文本结果写入文件；指定 `-` 时写入标准输出 |
| `-h`、`--help` | 显示命令帮助 |

例如，查看 `app.log` 中错误记录前后各一行；输出中的行号是原文件行号，不是筛选后的序号：

```sh
logloom error-context ./app.log --before 1 --after 1
```

```text
./app.log:12:   2026-12-17T09:00:00Z INFO 请求开始
./app.log:13: > 2026-12-17T09:00:01Z ERROR 数据库连接超时
./app.log:14:   2026-12-17T09:00:02Z INFO 请求结束
```

没有符合条件的错误记录时，命令会输出：`没有找到符合条件的 ERROR、FATAL 或 CRITICAL 日志。`

仓库提供了可直接运行的 JSONL 样例 [examples/error_context_export/service.jsonl](examples/error_context_export/service.jsonl)。下面的命令导出匹配数据库连接池错误的两行前文和一行后文：

```sh
cargo build --locked
logloom error-context-export examples/error_context_export/service.jsonl \
  --query 'database connection pool exhausted' \
  --before 2 --after 1 \
  --output ./error-context.txt
cat ./error-context.txt
```

`error-context` 与 `error-context-export` 共用同一套筛选和上下文规则。省略 `--output` 时结果写入标准输出，`--output -` 也会显式选择标准输出；写入文件后，终端会显示导出路径。

示例输出如下：

```text
错误上下文（1 条命中）：
examples/error_context_export/service.jsonl:2:   {"timestamp":"2026-12-22T08:00:01Z","level":"INFO","service":"api","request_id":"req-42","message":"request accepted"}
examples/error_context_export/service.jsonl:3:   {"timestamp":"2026-12-22T08:00:02Z","level":"WARN","service":"database","message":"connection pool near capacity"}
examples/error_context_export/service.jsonl:4: > {"timestamp":"2026-12-22T08:00:03Z","level":"ERROR","service":"database","request_id":"req-42","message":"database connection pool exhausted"}
examples/error_context_export/service.jsonl:5:   {"timestamp":"2026-12-22T08:00:04Z","level":"INFO","service":"database","message":"retry scheduled"}
```

### 时间窗口上下文子命令用法

`time-window-context` 按指定时间范围筛选一个或多个日志文件，包含起止边界，按事件时间排序，并从各自来源补充窗口内记录前后的原始日志行。报告保留来源路径和原始行号，写入 Markdown 文件；输入日志只读，不会被修改。

```text
logloom time-window-context <日志文件...> --from <时间> --to <时间> [--before N] [--after N] [--output <Markdown路径>]
```

例如，导出两份服务日志在 2026-12-19 10:00 至 10:05 UTC 之间的记录，并为窗口内记录各显示同一文件前后两行：

```sh
logloom time-window-context ./api.log ./worker.log \
  --from '2026-12-19T10:00:00Z' --to '2026-12-19T10:05:00Z' \
  --before 2 --after 2 --output ./incident-window.md
```

`--from`、`--to` 支持日期、ISO 8601 时间和 Unix 时间戳；边界时间的记录也会包含在报告中。对每条窗口内的命中记录，`--before` 与 `--after` 分别指定从同一来源补充的前后行数，默认均为 5；`--output` 省略时报告写入标准输出。仓库中的真实 CLI 冒烟验证可在构建后运行：

```sh
cargo build --locked
python3 scripts/smoke_time_window_context.py --bin target/debug/logloom
```

### 错误事件子命令用法

`error-events` 将多行异常堆栈作为完整事件查看，也会列出普通的单行错误日志。

```text
logloom error-events <日志文件...> [--query TEXT] [--level LEVEL] [--from TIME] [--to TIME] [--json]
logloom 错误事件 <日志文件...> [--关键词 TEXT] [--级别 LEVEL] [--起始时间 TIME] [--结束时间 TIME] [--json]
```

Python Traceback 和 Java 异常堆栈会合并为一个错误事件，而不是按堆栈中的每一行分别列出；紧邻堆栈前的 `ERROR`、`FATAL` 或 `CRITICAL` 标题也会并入同一事件。未组成堆栈的普通错误日志仍作为独立事件显示。每个事件保留来源文件和原始起止行号，便于回到日志定位。可用 `--query`（或 `--关键词`）按文本搜索、`--level`（或 `--级别`）按级别筛选，并用 `--from`、`--to`（或 `--起始时间`、`--结束时间`）限定时间范围；指定 `--json` 可输出 JSON。没有匹配事件时会显示易读的提示，而不是只返回空白输出。

```sh
logloom error-events ./app.log --query database --level ERROR
logloom 错误事件 ./app.log --关键词 数据库 --起始时间 '2026-12-17T09:00:00Z'
cat ./app.log | logloom error-events - --json
```

仓库中的真实 CLI 烟测会生成临时日志并核对完整堆栈、原始起止行号、普通日志排除、筛选结果和无匹配提示：

```sh
cargo build --release
bash scripts/smoke_stacktrace_grouping.sh target/release/logloom
```

烟测生成的 `service.log` 中，第 7–13 行是一个完整的 Python 异常：带时间的 `ERROR` 标题、Traceback 标记、两个调用帧及其源码行、最终 `ValueError`。夹具中的其他记录用于检查是否错误合并或漏掉筛选条件：

| 原始行号 | 输入 | 核对内容 |
| --- | --- | --- |
| 1、5、17 | `ordinary-info-*`，级别为 `INFO` | 不作为错误事件输出 |
| 2–4 | `standalone-error-smoke`、两个 `adjacent-error-*-smoke` | 三条独立错误均保留，相邻错误不误合并 |
| 6 | `early-time-filter-control-smoke`，含目标关键词，`ERROR`，`10:00:01Z` | 仅早于开始时间，应被 `--from` 排除 |
| 7–13 | `traceback-header-smoke` 至 `ValueError: traceback-smoke-invalid-value`，`ERROR`，`10:00:02Z` | 合并为一个事件，保留全部原文和 `7-13` 行号 |
| 14 | `query-filter-control-smoke: unrelated failure`，`ERROR`，`10:00:02Z` | 级别、时间均符合，但缺少目标关键词，应被 `--query` 排除 |
| 15 | `level-filter-control-smoke`，含目标关键词，`FATAL`，`10:00:02Z` | 关键词、时间均符合，应被 `--level ERROR` 排除 |
| 16 | `time-filter-control-smoke`，含目标关键词，`ERROR`，`10:00:04Z` | 仅晚于结束时间，应被 `--to` 排除 |

下面从脚本中提取同一份夹具，直接运行真实 CLI；无需浏览器。时间均为 `2026-12-17` 的 UTC 时间，开始和结束边界包含在内：

```sh
fixture=$(mktemp "${TMPDIR:-/tmp}/logloom-events.XXXXXX")
sed -n "/^cat >.*<<'LOG'$/,/^LOG$/p" scripts/smoke_stacktrace_grouping.sh | sed '1d;$d' > "$fixture"
target/release/logloom error-events "$fixture"
cat "$fixture" | target/release/logloom error-events - \
  --query traceback-smoke-invalid-value --level ERROR \
  --from 2026-12-17T10:00:02Z --to 2026-12-17T10:00:02Z
target/release/logloom error-events "$fixture" --query no-such-error-event-smoke-token
rm "$fixture"
```

无筛选时为 8 个事件；上述标准输入组合筛选的输出为以下完整异常，最后一个无匹配查询输出 `没有找到符合条件的错误事件。`：

```text
错误事件（1 条）：

stdin:7-13 [ERROR] ValueError: traceback-smoke-invalid-value
2026-12-17T10:00:02Z ERROR traceback-header-smoke: request failed
Traceback (most recent call last):
  File "/srv/worker.py", line 17, in parse
    return int(value)
  File "/srv/worker.py", line 8, in load
    return payload.strip()
ValueError: traceback-smoke-invalid-value
```

### 实时跟随子命令用法

```text
logloom follow <日志文件...> [--file <日志文件>] [-q|--query <关键词>] [--level <级别>] [--color auto|always|never]
logloom 实时跟随 <日志文件...> [--文件 <日志文件>] [--关键词 <词>] [--级别 <级别>] [--颜色 auto|always|never]
```

| 参数 | 作用 |
| --- | --- |
| `<日志文件...>` | 要跟随的文件路径。位置参数与 `--file` 合计至少指定一个文件 |
| `--file`、`--文件` | 显式指定日志文件，可重复使用，也可与位置参数混合 |
| `-q`、`--query`、`--关键词` | 显示包含所有关键词的新日志行 |
| `--level`、`--级别` | 显示指定级别的新日志行，可与关键词筛选组合 |
| `--color`、`--颜色` | 设置输出颜色模式，支持 `auto`、`always` 和 `never` |
| `-h`、`--help` | 显示用法和示例 |

- `auto`（默认）在标准输出连接终端且未设置 `NO_COLOR` 时高亮。管道、文件重定向或设置了 `NO_COLOR` 时使用纯文本。
- `always` 强制高亮，优先于 `NO_COLOR`。
- `never` 始终以纯文本输出。

```sh
logloom follow --file ./app.log --file ./worker.log --query timeout --level ERROR --color always
```

## 错误分组摘要

`error-clusters`（中文别名 `错误归并`）将多份日志中的 `ERROR`、`FATAL` 和 `CRITICAL` 记录按级别、规范化错误类型和规范化消息正文分组。归一化会处理请求编号等易变化的值。终端表格按出现次数从高到低排列，显示级别、规范化消息、首次与最近出现的时间及对应的 `来源文件:行号`。组内时间均无法解析时，位置按读取顺序确定。

在仓库根目录运行以下命令可查看跨文件的连接池错误，并按级别与包含边界的时间范围筛选。

```sh
logloom error-clusters examples/error_groups/api.jsonl examples/error_groups/worker.jsonl

logloom 错误归并 examples/error_groups/api.jsonl examples/error_groups/worker.jsonl \
  --level ERROR --from '2026-12-10T10:00:00Z' --to '2026-12-10T10:10:00Z'
```

第一条命令得到 5 组、16 条错误日志。数据库连接池错误出现 12 次，首次位于 `api.jsonl:2`，最近一次位于 `worker.jsonl:4`。第二条命令得到同一组的 11 条记录，筛选后的最近位置为 `worker.jsonl:3`。

从仓库根目录一键验证归并结果。脚本使用 Cargo 构建当前代码，检查分组计数、首次和最近位置，以及中文别名的空结果提示。

```sh
python3 scripts/smoke_error_clusters.py
```

可用 `--bin target/release/logloom` 验证已构建的可执行文件。

### 分组报告

`error-clusters` 默认使用 `--format text`，也可选用 JSON、Markdown 或 HTML 报告。`error-summary` 使用相同的分组规则，调用时需显式指定 `--format json|markdown|html`。

```sh
logloom error-summary examples/error_groups/api.jsonl examples/error_groups/worker.jsonl \
  --from '2026-12-10T10:00:00Z' \
  --to '2026-12-10T10:10:00Z' \
  --format json --share --output ./error-summary-share.json

logloom error-summary examples/error_groups/api.jsonl examples/error_groups/worker.jsonl \
  --from '2026-12-10T11:00:00Z' \
  --to '2026-12-10T11:02:00Z' \
  --level FATAL \
  --format markdown --output ./error-summary.md

logloom error-summary ./app.jsonl --service api \
  --format html --output ./error-summary.html
```

前两个示例使用 `examples/error_groups/` 下的 API 和 worker 两个 JSONL 文件。样例没有 `service` 或 `service.name` 字段，因此不添加 `--service`；最后一个示例中的 `app.jsonl` 需要实际包含匹配的服务字段。

| 参数 | 作用 |
| --- | --- |
| `<日志文件...>` | 要合并的一个或多个普通文本或 JSONL 日志文件 |
| `--from <时间>`、`--to <时间>` | 按包含边界限定时间范围 |
| `--level <级别>` | 只保留指定级别，例如 `ERROR` |
| `--service <服务>` | 按 JSON 中的 `service` 或 `service.name` 字段筛选 |
| `--format text\|json\|markdown\|html` | 选择文本表格或报告格式。`text` 适用于 `error-clusters` 和 `错误归并` |
| `--share` | 将 JSON 改为脱敏共享报告；HTML 无需此项，与 `text` 或 Markdown 组合时报错 |
| `--output <路径>` | 可选；指定报告文件，省略时输出到标准输出 |
| `-h`、`--help` | 显示命令帮助 |

`--format json --share` 和 HTML 输出便于分享的脱敏报告：会尽量遮蔽可识别的密码、令牌、密钥、邮箱和 IPv4 地址，不包含完整 `entries`、`raw` 或解析后的 `fields`，并将来源缩减为文件名；每个分组最多列出 3 条脱敏消息样例，同时保留计数、出现时间和位置等摘要。脱敏基于模式匹配，无法保证覆盖所有敏感内容，分享前仍应人工检查报告。共享 JSON 包含 `total_entries`、`total_groups`、筛选条件和 `groups`；HTML 是可独立打开的静态中文报告，无需额外添加 `--share`。

不加 `--share` 的 JSON 保持旧版完整记录输出，适合需要 `entries` 的现有脚本。Markdown 报告列出筛选条件、首次与最近出现时间、分组计数，以及每条记录的来源、行号和原文。这两种原文报告可能包含敏感内容，不应视作脱敏报告直接分享；`--format markdown --share` 会明确报错，不会生成脱敏 Markdown。

无匹配时仍会生成零计数报告：JSON 的 `groups` 为空，HTML 和 Markdown 显示没有匹配错误的空状态。省略 `--output` 时，所选格式内容直接写到标准输出，便于管道处理。

### 网页工作台与 API

从仓库根目录启动网页工作台并载入同一组样例。

```sh
logloom ./examples/error_groups/api.jsonl ./examples/error_groups/worker.jsonl
```

在浏览器中打开终端打印的本机地址，进入结果区的“重复异常归并”面板。

- 按需填写服务、错误级别、开始时间和结束时间，再点击“筛选错误分组”。服务精确匹配 `service` 或 `service.name`；错误级别可选全部、`ERROR`、`FATAL` 或 `CRITICAL`；时间输入使用浏览器本地时区，结束时间不能早于开始时间。
- 查看“当前分组条件”和“命中 N 组、M 条错误日志”。分组专用条件还会叠加上方日志搜索的关键词、级别、来源、时间和字段筛选；点击“重置分组条件”只清空分组专用条件，不清除上方搜索条件。
- 每组显示出现次数和首次、最近出现的时间及位置。展开分组可查看原始记录的来源、行号和内容。点击“查看前后原文”打开上下文，点击“筛选此组”将日志结果限制为该错误组。
- 点击“下载 JSON 报告”或“下载 HTML 报告”，按当前已应用的条件导出脱敏共享报告，分别保存为 `logloom-error-groups.json` 或 `logloom-error-groups.html`。下载不包含完整原始记录；加载或导出过程中按钮暂时禁用。
- 没有匹配错误时显示零组、零条和空状态提示，可调整服务、级别或时间范围，或重置分组条件并检查上方搜索条件。零命中也能下载报告，用于记录此次筛选结果。

`GET /api/error-groups` 返回 `total_groups`、`total_entries`、`filters` 和 `groups`。每组包含出现次数、首尾时间和位置，以及原始记录 `entries`。`GET /api/error-groups/report` 导出脱敏共享报告，接受 `format=json|html`，默认输出 JSON。两个接口都接受 `group_service`、`group_level`、`group_from` 和 `group_to`。

将以下命令中的 `8080` 替换为终端打印的端口。第一条查询与命令行筛选示例相同的 1 组、11 条错误日志，第二条将相同条件下的 HTML 报告保存到本地。

```sh
curl 'http://127.0.0.1:8080/api/error-groups?group_level=ERROR&group_from=2026-12-10T10%3A00%3A00Z&group_to=2026-12-10T10%3A10%3A00Z'

curl -o ./error-groups.html \
  'http://127.0.0.1:8080/api/error-groups/report?format=html&group_level=ERROR&group_from=2026-12-10T10%3A00%3A00Z&group_to=2026-12-10T10%3A10%3A00Z'
```

## 错误日志时间段比较

`error-window-compare` 将两个时间段内带有可识别时间戳的 `ERROR`、`FATAL` 和 `CRITICAL` 日志分别按级别、错误类型和规范化消息分组，再统计错误组新增、消失、次数增加、次数减少或未变化。其他级别、缺少可识别时间戳的日志以及时间段之外的记录不会计入。请求编号等动态值会归一化，展开结果可查看两侧的原始日志行、来源和行号。两个时间段都包含开始和结束时刻。

以下示例使用 UTC 时间比较同一错误在前后时间段的次数变化：

```sh
cat > /tmp/error-windows.jsonl <<'EOF'
{"timestamp":"2026-12-01T10:00:00Z","level":"ERROR","msg":"ValueError: database unavailable request_id=before-1"}
{"timestamp":"2026-12-01T10:30:00Z","level":"ERROR","msg":"ValueError: database unavailable request_id=before-2"}
{"timestamp":"2026-12-01T12:00:00Z","level":"ERROR","msg":"ValueError: database unavailable request_id=after-1"}
{"timestamp":"2026-12-01T12:15:00Z","level":"ERROR","msg":"TypeError: request expired"}
EOF

logloom error-window-compare /tmp/error-windows.jsonl \
  --before-from '2026-12-01T10:00:00Z' --before-to '2026-12-01T11:00:00Z' \
  --after-from '2026-12-01T12:00:00Z' --after-to '2026-12-01T13:00:00Z'
```

四个时间参数均为必需项，支持 `YYYY-MM-DD`、ISO 8601 和 Unix 时间戳；`--json` 可输出包含两侧分组和原始日志行的 JSON。命令行时间示例使用 UTC。网页工作台在“错误日志”区域的“比较两个时间段”表单中分别填写左侧和右侧的开始、结束时间，再点击“比较错误日志”；输入框按浏览器本地时区显示，结束时间包含所选分钟内的记录。展开变化行可查看两侧的来源、行号和原文。

| 参数 | 作用 |
| --- | --- |
| `<日志文件...>` | 要比较的一个或多个普通文本或 JSONL 日志文件 |
| `--before-from <时间>`、`--before-to <时间>` | 左侧（之前）时间段的起止时间，包含边界 |
| `--after-from <时间>`、`--after-to <时间>` | 右侧（之后）时间段的起止时间，包含边界 |
| `--json` | 以 JSON 输出统计、两侧分组和原始记录 |
| `-h`、`--help` | 显示命令帮助 |

## 发布前后错误日志对比

`error-log-compare` 用两份日志检查发布后是否出现新错误、哪些错误出现次数增加。第一个文件是发布前，第二个是发布后；支持普通文本和 JSONL，运行时离线、只读输入，不启动网页服务，也不上传日志。

```text
logloom error-log-compare <发布前日志> <发布后日志> [--json | --output <报告路径>]
```

在仓库根目录使用已构建的程序运行以下命令。`examples/error-diff/` 中的两份小型合成日志覆盖全部五类变化，时间戳使用 UTC：

```sh
./target/release/logloom error-log-compare \
  examples/error-diff/before.jsonl examples/error-diff/after.jsonl
```

终端预期包含：

```text
错误组变化：新增 1，消失 1，次数增加 1，次数减少 1，未变化 1
```

| 错误组 | 发布前次数 | 发布后次数 | 差值（后 − 前） | 分类 |
| --- | --- | --- | --- | --- |
| `FATAL / QueueError` | 1 | 3 | +2 | 次数增加 |
| `ERROR / DatabaseError` | 2 | 1 | −1 | 次数减少 |
| `ERROR / LegacyError` | 1 | 0 | −1 | 消失 |
| `ERROR / PaymentError` | 0 | 1 | +1 | 新增 |
| `CRITICAL / ConfigError` | 1 | 1 | 0 | 未变化 |

新增指发布前为 0、发布后大于 0；消失则相反。两侧均有记录时，按出现次数比较增加、减少或未变化。这里统计的是**错误组数量**；例如队列错误增加了 2 条记录，但只计为 1 个“次数增加”的组。

本例新增的 `PaymentError` 来自 `examples/error-diff/after.jsonl:7`。CLI 会显示该原始行及来源位置，可直接用上面的命令复现。

### 如何理解分组和来源

- 只比较 `ERROR`、`FATAL` 和 `CRITICAL`，复用 `error-summary` 的 `(level, normalized_type, normalized_body)` 分组规则。错误类型来自结构化异常字段或消息开头的异常名称；同一正文的不同错误级别仍是不同组，来源文件和服务名不属于分组键。
- 规范化会替换常见日期、时间及 `request_id`、`trace_id` 等编号形式，并统一正文大小写、折叠空白。样例中不同请求编号的数据库错误因此归为一组；这不是逐字匹配，也不是模糊相似度聚类，不会抹去所有数字，例如 `item 41` 与 `item 42` 仍不同。
- 结果按次数差值的绝对值降序排列；相同差值按完整分组键 `(level, normalized_type, normalized_body)` 升序排列，重复运行排序稳定。
- 终端每组每侧最多展示 3 条原文，同时列出该组在两侧的**全部来源文件和原始行号**，行号从 1 开始。例如队列错误来自 `examples/error-diff/before.jsonl:5` 和 `examples/error-diff/after.jsonl:3, 4, 5`。JSON 中的 `rows[].before.entries`、`rows[].after.entries` 保留存在一侧的全部原始记录和位置，不受终端样例数限制。

两侧摘要分别列出总记录数、错误记录数、其他已识别级别记录数和未识别级别记录数。本例发布前共 7 条、错误 5 条，发布后共 8 条、错误 6 条；两侧各有 1 条 `INFO` 和 1 条未识别的 `NOTICE`，都不参与错误分组。时间范围覆盖该文件中**所有可识别的时间戳**，不只看错误；没有时间戳的错误仍参与文件对比，没有有效时间时显示“无可识别时间戳”。

文本结果还会分别说明哪一侧为空、没有错误记录或有无法识别日志级别的记录。普通文本日志仍受支持；只有无法识别级别的记录不会计入错误模式。若一侧为空或记录级别无法识别，“新增”或“消失”只按实际读到且可识别的记录分类，不能据此断定日志采集完整或某故障确由发布引入。

### JSON 与报告文件

`--json` 将完整 JSON 输出到标准输出；`--output` 将同样结构的 JSON 写入报告文件，两者互斥。JSON 包含 `before`、`after` 两侧摘要、分类统计 `counts` 和变化列表 `rows`：

```sh
./target/release/logloom error-log-compare \
  examples/error-diff/before.jsonl examples/error-diff/after.jsonl --json

report_dir=$(mktemp -d "${TMPDIR:-/tmp}/logloom-release.XXXXXX")
./target/release/logloom error-log-compare \
  examples/error-diff/before.jsonl examples/error-diff/after.jsonl \
  --output "$report_dir/comparison.json"
printf '报告位置：%s\n' "$report_dir/comparison.json"
```

只有显式指定 `--output` 才会写入报告；程序会拒绝将报告写回任一输入日志。请使用新的报告路径，已有的其他报告文件可能被覆盖；也不要用 shell 的 `>` 将标准输出重定向到输入日志，因为 shell 会在程序运行前截断该文件。报告含完整原文、来源路径和请求编号，不会自动脱敏；公开分享前应人工检查和脱敏。

### 无变化与无错误

以下命令分别演示两种正常结束的情况：

```sh
./target/release/logloom error-log-compare \
  examples/error-diff/before.jsonl examples/error-diff/before.jsonl
./target/release/logloom error-log-compare \
  examples/error_groups/quiet.jsonl examples/error_groups/quiet.jsonl
```

- **有错误但无分组变化**：第一条命令的新增、消失、增加、减少均为 0，未变化为 4，并提示“两侧错误分组及次数一致，未发现错误分组变化（无差异）。”分组及次数相同并不保证原文逐字相同。
- **两侧均无可识别错误**：第二条命令全部分类计数为 0，JSON 的 `rows` 为空，并提示“两侧日志均无可识别的错误记录，暂无错误分组可对比。”空文件同样不会凭空产生差异；只有一侧无错误时，另一侧的组会按方向列为新增或消失。

这些结果只说明输入日志中观察到的错误分组及次数，不是健康检查结论。原始次数不是错误率，对比也不能证明发布造成了故障；应结合采样时长、流量、采集规则和监控复核。若要在同一批日志中限定两个时间窗口，请用 `error-window-compare`（只纳入带有效时间的记录）；通用 `compare --level error` 适合快速查看错误消息组的新增、移除和持续情况，`error-log-compare` 则提供更完整的错误类型分组、次数变化及报告内容。

## 错误时间线

`error-timeline` 按固定时间窗口聚合 `ERROR`、`FATAL` 和 `CRITICAL` 日志，显示每个时间桶中的错误记录数及对应原始记录。`--window` 指定窗口长度，默认 `5m`，支持秒、分钟和小时，并按 Unix 时间对齐。每个桶使用 `[开始时间, 结束时间)` 半开区间；Markdown 中的桶边界和记录时间以 UTC 显示，JSON 中的时间戳为 Unix 秒。`--from` 和 `--to` 的筛选边界均包含在内；日期格式的 `--to` 包含整天，精确到分钟的 `--to` 包含整分钟。时间参数支持日期、ISO 时间和 Unix 时间戳，建议在命令行使用带时区的 ISO 时间以明确时区。

`--source`、`--service` 和 `--level` 分别按来源、服务及错误级别筛选。默认输出 Markdown，使用 `--format json`（或 `--json`）输出 JSON，`--output <路径>` 可写入报告文件，但不能覆盖输入日志。未设置时间边界时，缺失或无法解析时间戳的匹配错误会单独列出；设置任一时间边界后不包含这些记录。输出保留来源文件和原始行号，可用结果中的行号回查上下文。

网页工作台可通过左侧“错误时间线”导航，或在“日志分析”页面点击“错误时间线”按钮进入。每条错误记录旁的“定位日志”按钮会跳转到对应来源和行号；网页时间输入和显示使用浏览器本地时区。

```sh
logloom error-timeline ./api.jsonl ./worker.log \
  --window 5m \
  --from '2026-12-15T10:00:00Z' --to '2026-12-15T10:30:00Z'

logloom error-timeline ./api.jsonl --json --output ./errors.json
logloom context --file ./api.jsonl --line 42 --before 2 --after 2
```

上下文示例中的 `42` 应替换为错误时间线结果中 `./api.jsonl` 对应记录的行号。

## 错误趋势

`error-trend`（中文别名：`错误趋势`）按固定时间窗口统计 `ERROR`、`FATAL` 和 `CRITICAL` 日志的数量变化，并按出现次数列出常见错误消息。可读取一个或多个普通文本或 JSONL 日志文件，也可使用 `-` 从标准输入读取。时间戳按上文的日志识别规则解析，包括 `timestamp`、`@timestamp`、`time`、`ts` 字段和普通文本中的常见时间写法。

`--window` 设置窗口长度，默认为 `5m`，支持秒、分钟、小时和天，例如 `30s`、`5m`、`2h`、`1d`。时间桶按 Unix 时间对齐，区间为 `[开始时间, 结束时间)`；JSON 中窗口边界及首末时间使用 Unix 秒。`--from` 和 `--to` 的边界均包含在内，支持 `YYYY-MM-DD`、ISO 8601 和 Unix 时间戳。建议使用带时区的 ISO 时间明确时区。

`--source`、`--service` 和 `--level` 可分别按来源、服务和错误级别筛选，`--top` 控制错误消息排行数量。未设置时间范围时，没有可解析时间戳的匹配错误会计入匹配数量，并在 `untimestamped_records` 中列出来源、原始行号、原始时间字段、原文和级别；设置 `--from` 或 `--to` 后，这些无法判断是否位于范围内的记录会被排除。`--format table` 是默认输出，`--format json` 或 `--json` 输出 JSON，`--output <路径>` 将结果写入文件；省略 `--output` 时输出到标准输出。无匹配时会显示零计数和空结果，空输入日志也会单独提示。

JSON 汇总中的 `input_count` 是载入的总行数，可区分空日志与有输入但筛选后无匹配的情况。

JSON 汇总包含 `window_seconds`、`matched_count`、`timestamped_count`、`untimestamped_count`、`peak_window`、`buckets`、`top_errors` 和 `untimestamped_records`。`buckets` 中每项包含 `bucket_start`、`bucket_end`、`first_timestamp`、`last_timestamp` 和 `count`；`peak_window` 包含 `bucket_start`、`bucket_end` 和 `count`。`top_errors` 按频次排列，每项包含 `rank`、`error_type`、`levels`、`message`、`normalized_message`、`count`、`first_source` 和 `first_line_number`。同一规范化错误跨多个级别出现时合并计数，`levels` 按字母顺序列出该错误出现过的级别；使用 `--level` 可在汇总前筛选。`untimestamped_records` 中每项包含 `source`、`line_number`、`raw`、`original_timestamp` 和 `level`。峰值窗口取计数最高的窗口，若并列则取最早窗口。

下面使用仓库自带的 API 和 worker 日志，统计 5 分钟窗口中的错误，并将 JSON 汇总写入文件：

```sh
logloom error-trend examples/error_groups/api.jsonl examples/error_groups/worker.jsonl \
  --window 5m --from '2026-12-10T10:00:00Z' --to '2026-12-10T11:05:00Z' --top 10

logloom 错误趋势 examples/error_groups/api.jsonl examples/error_groups/worker.jsonl \
  --window 1d --format json --output ./error-trend.json
```

| 参数 | 作用 |
| --- | --- |
| `<日志文件...>` | 一个或多个普通文本或 JSONL 日志文件，使用 `-` 可读取标准输入 |
| `--window <时长>` | 时间窗口，默认 `5m`，支持秒、分钟、小时和天 |
| `--source <来源>` | 只统计指定来源 |
| `--service <服务>` | 只统计指定服务 |
| `--level <级别>` | 只统计指定错误级别 |
| `--from <时间>`、`--to <时间>` | 限定包含起止边界的时间范围 |
| `--top <数量>` | 限制错误消息排行条目数 |
| `--format table\|json`、`--json` | 选择表格或 JSON 输出 |
| `--output <路径>` | 可选；将结果写入文件，省略时输出到标准输出 |
| `-h`、`--help` | 显示命令帮助 |

## 时间桶摘要

`time-bucket-summary` 将可识别时间戳的日志按固定窗口汇总，并分别统计每个桶中的各级别记录数。`--window` 指定窗口长度，例如 `15m`；桶边界按 UTC 对齐，采用左闭右开区间 `[开始时间, 结束时间)`，因此恰好落在边界的记录属于新桶。错误峰值是错误级别记录数最高的桶，表示记录数量而非错误率。没有可解析时间戳时，不会生成时间桶或错误峰值，并会显示提示；输入记录数和无有效时间戳数仍会如实显示。

下面的合成 JSONL 覆盖 `INFO`、`WARN`、`ERROR`、`FATAL`，包含相邻时间桶边界上的记录以及多个时间段：

```sh
logloom time-bucket-summary examples/time_bucket_summary/events.jsonl --window 15m
```

本例的桶从 UTC `10:00` 开始，以 15 分钟为间隔。`10:14:59Z` 计入 `[10:00, 10:15)`，而恰好在 `10:15:00Z` 的记录计入 `[10:15, 10:30)`。第二个桶包含 2 条 `ERROR` 和 1 条 `FATAL`，因此是错误峰值桶，共 3 条错误级别记录；这说明计数集中在哪个窗口，不代表错误率或根因。

| UTC 时间桶 | INFO | WARN | ERROR | FATAL | 错误级别合计 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `[10:00, 10:15)` | 1 | 1 | 1 | 0 | 1 |
| `[10:15, 10:30)` | 0 | 0 | 2 | 1 | 3 |
| `[10:30, 10:45)` | 1 | 1 | 0 | 0 | 0 |
| `[10:45, 11:00)` | 1 | 0 | 1 | 0 | 1 |

完整样例与逐桶说明见 [`examples/time_bucket_summary/README.md`](examples/time_bucket_summary/README.md)。

## 错误高峰

`peaks` 按固定的 1 分钟或 5 分钟窗口统计 `ERROR`、`FATAL` 和 `CRITICAL` 记录，默认使用 1 分钟窗口；`--granularity` 与 `--window` 可指定 `1m` 或 `5m`。窗口按 UTC 固定边界对齐。可用 `--from`、`--to` 或两者限定时间范围，范围端点均包含；时间支持 `YYYY-MM-DD`、ISO 8601 时间和 Unix 时间戳，省略时区时按 UTC 解释。只指定起点时统计该时间及之后，只指定终点时统计截至该时间。

输出说明统计范围、错误记录总数、有效和无效时间戳数量，并按 UTC 时间先后显示最高桶。时间范围只筛选带有效时间戳的错误：范围外的记录不计入结果；缺少或无效时间戳的错误始终计入总数并单独计数，但不进入时间桶。每个最高桶会展示代表来源、原始日志和可复制的上下文命令。没有错误时会输出“未发现错误记录。”

```text
cargo run --locked -- peaks --granularity 1m <日志文件>...
cargo run --locked -- peaks --granularity 5m <日志文件>...
```

下面使用仓库中的脱敏 JSONL 样例，跨文件统计 1 分钟错误高峰。样例包含 `INFO` / `WARN` 普通日志、多个错误级别、两个并列高峰，以及一条格式错误和一条日期无效的错误时间戳：

```sh
cargo run --locked -- peaks --granularity 1m \
  examples/error_peaks/api.jsonl examples/error_peaks/worker.jsonl
```

命令会统计 6 条错误，其中 4 条有有效时间戳，2 条因时间戳无效而不进入时间桶。两个并列的最高桶按 UTC 时间先后输出；每个桶同时列出代表原始日志和可复制的上下文命令：

```text
统计时间范围：全部时间（未指定时间边界）
错误记录总数：6
有效时间错误记录：4
无有效时间错误记录：2
错误高峰（1m，UTC 固定窗口）：
2026-12-23T10:00:00Z | 2 条 | 代表来源：examples/error_peaks/api.jsonl:2
代表日志：{"timestamp":"2026-12-23T10:00:12Z","level":"ERROR","service":"api","request_id":"req-demo-01","message":"上游服务请求超时"}
上下文命令：logloom context --file 'examples/error_peaks/api.jsonl' --line 2
2026-12-23T10:02:00Z | 2 条 | 代表来源：examples/error_peaks/api.jsonl:5
代表日志：{"timestamp":"2026-12-23T10:02:10Z","level":"ERROR","service":"api","request_id":"req-demo-02","message":"支付网关请求超时"}
上下文命令：logloom context --file 'examples/error_peaks/api.jsonl' --line 5
```

使用 `context` 命令可按峰值结果中的来源和行号查看同一文件内的前后文；下例查看第二个峰值桶的首条错误及其前后一行：

```sh
cargo run --locked -- context \
  --file examples/error_peaks/api.jsonl --line 5 --before 1 --after 1
```

上下文命令会用 `>` 标记命中行。若要回查 `worker.jsonl` 中同一时间桶的记录，可指定 `--file examples/error_peaks/worker.jsonl --line 4`。完整样例说明见 [`examples/error_peaks/README.md`](examples/error_peaks/README.md)。

## 精确错误消息排行

`error-message-rank`（中文别名：`错误消息排行`）按完整错误消息统计 `ERROR`、`FATAL` 和 `CRITICAL` 记录。它保留消息中的数字和其他原文内容；例如 `request_id=41` 与 `request_id=42` 属于不同消息，不会像规范化错误分组那样合并易变化的值。结果按次数从高到低排列；次数相同时按完整消息升序排列。没有可解析时间的记录在时间栏显示“未解析”。

CLI 示例：

```sh
logloom error-message-rank ./api.jsonl ./worker.log --top 10
cat ./app.log | logloom error-message-rank - --top 5 --json
```

在网页工作台中载入日志后，打开“错误消息排行”并按需筛选；选择排行项可查看对应错误记录，再点击“查看前后文”跳转到原始来源和行号上下文。错误趋势和错误摘要中的规范化分组仍用于合并动态值相同的错误类型；精确排行则用于区分每条完整消息。

## 事件时间线

`event-timeline` 将一个或多个日志文件整理为事件时间线。可指定时间窗口，并按级别、关键词和起止时间筛选；结果可导出为便于阅读的 Markdown，或供后续处理的 JSON。每条事件都会保留来源文件和原始行号，可据此回到 `source:line` 对应的原始日志位置。命令只读取日志，不会修改原始文件。

```text
logloom event-timeline <日志文件...> --window 5m --level ERROR --query timeout --format markdown|json [--from ... --to ...] [--output ...]
```

参数说明：

| 参数 | 作用 |
| --- | --- |
| `<日志文件...>` | 一个或多个普通文本或 JSONL 日志文件 |
| `--window <时长>` | 指定事件时间窗口，例如 `5m` 表示 5 分钟 |
| `--level <级别>` | 只保留指定级别，例如 `ERROR` |
| `--query <关键词>`、`-q` | 按关键词筛选日志内容 |
| `--from <时间>`、`--to <时间>` | 限定包含起止边界的时间范围；支持日期、ISO 8601 时间和 Unix 时间戳 |
| `--format markdown\|json` | 选择 Markdown 或 JSON 输出格式 |
| `--output <路径>` | 可选；将结果写入文件，省略时输出到标准输出 |

例如，筛选 2026 年 12 月 15 日 10:00 至 10:30 的超时错误，并保存为 Markdown；如需机器读取，可将格式和输出文件改为 JSON：

```sh
logloom event-timeline ./api.jsonl ./worker.log \
  --window 5m --level ERROR --query timeout \
  --from '2026-12-15T10:00:00Z' --to '2026-12-15T10:30:00Z' \
  --format markdown --output ./event-timeline.md

logloom event-timeline ./api.jsonl ./worker.log \
  --window 5m --level ERROR --query timeout \
  --format json --output ./event-timeline.json
```

在网页工作台中，通过“事件时间线”入口查看已载入日志，设置时间窗口、级别、关键词和时间范围后即可筛选。重要日志行可点击“收藏”添加收藏标记，并在“排查线索”中回看来源、原始行号和上下文；收藏或取消收藏都不会修改原始日志。

若要持续观察新事件，可使用 `--follow` 启动工作台。网页会自动开始实时跟随；也可在工作台运行期间通过实时跟随控件开始或暂停展示。跟随新日志时，事件时间线继续使用当前筛选条件，可与收藏标记配合保存需要后续处理的线索。

```sh
logloom --follow ./api.jsonl ./worker.log
```

使用 `--no-open` 时，可复制终端打印的本机地址，在浏览器中进入工作台的“事件时间线”入口。

## 事件摘要

`incident-brief` 将多份日志按本次命令指定的筛选条件和时间范围汇总为 Markdown 事件摘要。可组合关键词、级别、起止时间、来源和字段值筛选；起止时间边界均包含，`--value` 需要与 `--field` 一起使用。输入 `-` 可从标准输入读取日志；省略 `--output` 或将其指定为 `-` 时，摘要写入标准输出。

```text
logloom incident-brief <日志文件...> [--query <关键词>] [--level <级别>] [--from <时间>] [--to <时间>] [--source <来源>] [--field <字段> --value <值>] [--output <Markdown文件>]
```

发布版可按 CI 的真实流程构建并运行冒烟验证：

```sh
cargo build --release
python3 scripts/smoke_log_incident_brief.py target/release/logloom
```

也可直接用发布版 CLI 按筛选条件生成 Markdown；以下示例使用仓库样例日志：

```sh
cargo build --release --bin logloom
target/release/logloom incident-brief examples/error_groups/api.jsonl examples/error_groups/worker.jsonl \
  --query 'Database connection pool exhausted' \
  --level ERROR \
  --from '2026-12-10T10:00:00Z' --to '2026-12-10T10:11:00Z' \
  --field message --value 'Database connection pool exhausted' \
  --output ./incident-brief.md
```

摘要统计命中总数、可识别的时间范围和各级别数量；匹配记录按时间升序排列，没有时间戳的记录置后。每条记录保留来源文件路径和原始行号，重点错误会特别标记，便于回到日志定位。没有匹配记录时仍会生成 Markdown 文件，并显示“没有匹配到任何日志记录。”

生成后可用 macOS 的 `open` 或 Linux 桌面环境的 `xdg-open` 按系统文件关联打开，也可以在 Markdown 阅读器或编辑器中打开：

```sh
open ./incident-brief.md
```

Linux 桌面环境可运行 `xdg-open ./incident-brief.md`。

## Markdown 诊断报告

在仓库根目录运行以下命令，先在终端查看样例日志中的命中行及前后文，再用相同的关键词和级别筛选生成 Markdown 摘录。

```sh
cargo run --locked --quiet -- \
  --query 'demo-order-205' --level ERROR \
  --before-context 1 --after-context 1 \
  examples/request_timeline/gateway.jsonl examples/request_timeline/payments.jsonl

excerpt_dir=$(mktemp -d)
cargo run --locked --quiet -- diagnostic-export \
  examples/request_timeline/gateway.jsonl examples/request_timeline/payments.jsonl \
  --query 'demo-order-205' --level ERROR --before 1 --after 1 \
  --output "$excerpt_dir/logloom-diagnostic.md"
cat "$excerpt_dir/logloom-diagnostic.md"
```

终端以 `>` 标记网关日志第 5 行和支付日志第 2 行。摘录将这两行标记为“命中”，将附带的前后文标记为“上下文”。摘录按来源文件分组，保留原始行号、日志原文以及可识别的时间和服务名。前后文只取自命中行所在文件，同一文件中前后文重叠时，每行只保留一次。

| 参数 | 作用 |
| --- | --- |
| `--output <路径>`、`-o` | Markdown 输出文件，必填 |
| `--query <关键词>`、`-q` | 匹配原始日志或消息 |
| `--level <级别>` | 按日志级别筛选 |
| `--from <时间>`、`--to <时间>` | 限定包含边界的时间范围 |
| `--before <N>`、`--after <N>` | 设置每条命中记录前后的行数，默认各 3 行 |

也可以用 `-` 从标准输入读取日志。摘录记录筛选条件、命中数量和前后文设置。来源为相对路径时保留该路径，绝对路径只显示文件名。同一摘录中显示名称相同时会加编号区分。没有命中时仍会生成文件，命中数量为 0。

在网页工作台载入上述两份样例日志，在“搜索日志内容”中输入 `demo-order-205`，把“级别”设为 `ERROR`。点击命中行的“查看前后文”可以检查邻近日志。在“导出窗口”把“前文”和“后文”设为各 1 行，再点击“下载诊断摘录”。网页会按当前筛选下载全部命中及其前后文，使用固定文件名 `logloom-diagnostic.md`。网页的前后文默认各 5 行，可分别设置为 0 到 100 行。下载前会显示敏感信息提示，需要确认后才开始下载。

摘录保留原始日志，未自动脱敏。分享前请检查筛选词、来源路径、命中行和前后文，删除或遮盖密钥、访问令牌、账号和个人信息等敏感内容。

## JSONL 和 CSV 导出

`export` 必须同时提供 `--format jsonl|csv` 和 `--output`（或 `-o`）。输出路径指向任一输入日志时会报错，包括通过符号链接或 Unix 上的硬链接指向输入日志的情况。以下命令使用仓库中的样例日志按时间和级别筛选，第二条另加字段值条件。

```sh
logloom export examples/request_timeline/gateway.jsonl \
  examples/request_timeline/orders.log examples/request_timeline/payments.jsonl \
  --format jsonl --output ./errors.jsonl \
  --level ERROR --from '2026-12-10T10:16:00Z' --to '2026-12-10T10:16:00.250Z'

logloom export examples/request_timeline/gateway.jsonl \
  examples/request_timeline/orders.log examples/request_timeline/payments.jsonl \
  --format csv --output ./payments.csv \
  --level ERROR --from '2026-12-10T10:16:00Z' --to '2026-12-10T10:16:00.250Z' \
  --field error_code --value DEMO_TIMEOUT
```

JSONL 导出包含 `gateway.jsonl` 第 5 行和 `payments.jsonl` 第 2 行。CSV 导出只包含后者及表头。

筛选参数

| 参数 | 作用 |
| --- | --- |
| `--query <关键词>`、`-q` | 原始日志和消息的全文匹配，空格分隔的词需要全部出现 |
| `--level <级别>` | 不区分大小写的级别匹配 |
| `--source <文件>`、`--file` | 精确匹配来源 |
| `--from <时间>`、`--to <时间>` | 沿用普通 CLI 筛选的时间格式和包含边界规则，结束边界须等于或晚于开始边界 |
| `--field <字段>` | 要求字段存在；支持 JSON 字段（嵌套字段使用点号路径）和普通文本中的 `key=value` 字段 |
| `--value <值>` | 在字段值中做不区分大小写的包含匹配，需要同时提供 `--field` |

字段值分布统计可在网页工作台查看；命令行 `export` 支持按字段和值筛选，并将命中记录导出为 JSONL 或 CSV。

JSONL 每行是一条结构化记录。CSV 列固定为 `id`、`source`、`line_number`、`timestamp`、`level`、`message`、`raw` 和 `fields`。来源保留输入路径，标准输入显示为 `stdin`，行号保留原文件行号。结果按输入文件和文件内原始顺序输出，不按时间重新排序。

这里的 JSON 格式是 JSON Lines（JSONL），不是一个 JSON 数组；每行对应一条命中记录，包含来源、原始行号、解析出的时间和级别、消息、原始日志以及字段。例如：

```json
{"id":0,"source":"./app.jsonl","line_number":1,"timestamp":"2026-12-16T09:00:00Z","level":"ERROR","message":"数据库连接超时","raw":"{\"timestamp\":\"2026-12-16T09:00:00Z\",\"level\":\"ERROR\",\"request_id\":\"req-42\",\"message\":\"数据库连接超时\"}","fields":{"level":"ERROR","message":"数据库连接超时","request_id":"req-42","timestamp":"2026-12-16T09:00:00Z"}}
```

CSV 使用以上固定列名；`fields` 列保存 JSON 字段对象。包含逗号、引号或换行的单元格会按 CSV 规则加引号，并将单元格中的双引号写成两个双引号。

```text
id,source,line_number,timestamp,level,message,raw,fields
```

在网页结果区设置“开始时间”“结束时间”及其他筛选条件，再点击“导出 JSONL”或“导出 CSV”。文件会保留全部命中记录的来源路径、原始行号、时间、级别和原始日志内容。

## 从网页结果回到 CLI 和原始日志

网页工作台启动后，终端会打印 `本地日志工作台已启动：http://127.0.0.1:<端口>/`。复制这个地址即可进入结果页；使用 `--follow` 启动时，地址会带有 `?follow=1`，使用 `--no-open` 时不会自动打开浏览器。

网页结果区的排查路径如下

- 先用关键词、级别、来源、时间和 JSON 字段筛选，再点击一条实际匹配结果的“查看前后文”，展开同一来源文件中该行前后的原始日志。“匹配结果”标注的当前行是筛选命中；前后行只是邻近上下文，不一定符合筛选条件。收起上下文不会清除筛选条件或结果。结果卡和上下文保留来源及原文件行号，行号表示原始位置，不是筛选后的序号。若原日志已轮转或替换，或来源文件无法读取，前后文可能不完整；请确认载入的是正确且可读取的日志文件。
- “导出 JSONL”“导出 CSV”和“导出诊断片段”都使用当前筛选条件；导出的是全部匹配记录，不受“加载更多结果”分页影响。诊断片段的“前文”和“后文”行数可以在导出窗口中单独设置。
- 请求标识可以点击“请求上下文”，请求轨迹面板查询成功后可以点击“导出 Markdown”，下载包含时间、服务名、级别、来源、原始行号和原始内容的轨迹。
- 错误分组中的“原始日志上下文”和结果卡中的来源、行号可以用来回到输入文件；这些入口查看的是原始日志位置，不是按时间排序后的序号。

需要复制到终端继续排查时，可以使用与网页结果对应的命令

```sh
# 按级别筛选，并在每条命中行前后各显示上下文
logloom --level ERROR --before-context 2 --after-context 3 ./api.log

# 直接查看某个来源的第 42 行；--before/--after 默认各为 10
logloom context --file ./api.log --line 42 --before 10 --after 10

# 追踪跨文件的 request_id；默认输出可读文本
logloom request-trail req-42 ./api.log ./worker.log

# 追踪 trace_id 并输出机器可读 JSON
logloom request-trail trace-17 ./api.log ./jobs.log --kind trace_id --json
```

CLI 普通筛选和上下文输出采用 `来源:行号: 原始内容` 的形式；带上下文时，命中行前有 `>` 标记。来源是载入时的文件路径，多文件输入仍保留各自路径；标准输入的来源名为 `stdin`。行号从 1 开始，表示原文件中的物理行号，不会因为时间排序、分页或请求轨迹排序而改变。若要把网页的关键词、字段或时间条件保存为文件，可改用前面的 `export --format jsonl|csv`，或用 `diagnostic-export --output` 生成带上下文的 Markdown 文件。

## 无结果时的行为

- 普通 CLI 筛选会打印 0 条结果。`--level-stats` 会显示没有可识别级别或时间峰值的状态。
- `request` 和 `request-trail` 的文本输出会提示没有找到匹配日志。
- `request-trail --json` 会返回空的 `events` 和 `undated_events` 数组。
- `export` 无命中时会提示“没有匹配的日志；已写入空导出文件：<路径>”；JSONL 文件为空，CSV 文件仍保留表头。
- `diagnostic-export` 仍然生成 Markdown 文件，并记录命中数量为 0。
- 已载入日志且筛选无命中时，网页结果区显示“没有找到匹配的日志”，并禁用“导出 JSONL”和“导出 CSV”按钮。可继续调整当前筛选条件。

## 请求、堆栈和上下文排查

按字段和值精确查找请求记录

```sh
logloom request --field request_id --value req-001 ./日志目录
```

输出包含来源、行号、时间、级别、消息和原始日志。带可识别时间的记录会按时间排列，没有时间的记录会单独显示。时间跨度只代表匹配日志中最早和最晚时间戳之差。

按 JSON 字段和值筛选日志行

```sh
logloom json-filter ./app.jsonl --field level --value ERROR
logloom JSON筛选 ./logs --字段 context.service --值 payments
```

`json-filter` 递归读取指定目录，并逐行解析 JSON；字段和值采用精确匹配。字段路径使用点号访问嵌套对象，也支持数组下标，例如 `context.service`、`items.0.id`。命中时输出 `来源:行号: 原始内容`。字符串按原文匹配，数字、布尔值和 `null` 按 JSON 写法传值。格式错误的行会显示来源行号和解析错误后跳过；字段不存在、没有匹配记录或没有有效 JSON 行时会给出中文提示。与 `request` 不同，此命令只筛选 JSON，不匹配文本 `key=value`。

添加 `--output`（或 `--输出`）可把匹配记录按原始 JSON 行写入独立的 JSON Lines 文件；没有匹配时仍会创建空文件，便于脚本稳定处理。导出文件不能覆盖输入日志。仓库提供了合成日志和可直接运行的示例：

```sh
logloom json-filter examples/json_field_filter/events.jsonl \
  --field context.service --value payments --output ./payments.jsonl
```

命令会在终端保留来源与行号，同时将两条 `payments` 记录原样写入 `payments.jsonl`；遇到示例中的格式错误行时会显示该行号和解析错误并跳过。运行 `sh scripts/smoke_json_field_filter.sh` 可验证嵌套字段匹配、无匹配空文件、导出内容和格式错误提示。

### 使用 `trace` 串联跨文件请求

这几个请求轨迹命令的分工如下：

| 命令 | 适用场景 | 输出 |
| --- | --- | --- |
| `request` | 用 `--field` 和 `--value` 直接查找字段和值的精确匹配，支持多个文件和递归目录 | 终端文本 |
| `trace` | 用 `--request-id` 和可选的 `--field` 跨文件串联一次请求；字段和值均精确匹配 | 终端文本、`--json` 或独立的 `--html <路径>` |
| `request-trail` | 查询更宽的请求 ID/追踪 ID 轨迹，可用 `--kind`、`--field` 或 `--pattern` 选择标识方式 | 终端文本或 `--json` |
| `timeline` | 用可重复的 `--input` 汇总请求事件，并用 `--output` 导出报告 | Markdown 文件 |

`trace` 按字段和值精确查找一次请求在多份日志中的记录，默认字段是 `request_id`。下面的命令会在当前目录创建两份可直接复制的 JSONL 样例；其中有相同时间戳的记录，也有缺少时间戳的记录：

```sh
cat > api.jsonl <<'LOG'
{"timestamp":"2026-12-18T10:00:02Z","level":"INFO","request_id":"demo-42","trace_id":"trace-42","request":{"id":"nested-42"},"message":"API 收到请求"}
{"timestamp":"2026-12-18T10:00:03Z","level":"INFO","request_id":"demo-42","trace_id":"trace-42","request":{"id":"nested-42"},"message":"API 返回响应"}
{"level":"INFO","request_id":"demo-42","trace_id":"trace-42","request":{"id":"nested-42"},"message":"API 等待重试"}
LOG
cat > worker.jsonl <<'LOG'
{"timestamp":"2026-12-18T10:00:01Z","level":"INFO","request_id":"demo-42","trace_id":"trace-42","request":{"id":"nested-42"},"message":"worker 开始处理"}
{"timestamp":"2026-12-18T10:00:02Z","level":"INFO","request_id":"demo-42","trace_id":"trace-42","request":{"id":"nested-42"},"message":"worker 完成处理"}
{"level":"WARN","request_id":"demo-42","trace_id":"trace-42","request":{"id":"nested-42"},"message":"worker 没有时间戳"}
LOG
```

运行目标命令：

```sh
./target/debug/logloom trace --request-id demo-42 api.jsonl worker.jsonl
```

有可识别时间的命中会按时间升序稳定排列；时间相同时按照输入文件顺序和原始行号排列。没有可识别时间的命中不会混入时间线，而会按文件和原始行号单独列出。文本输出为中文摘要，每条记录都保留来源和原始行号（例如 `worker.jsonl:1`）、时间、级别、消息以及完整的“原始日志”；`--json` 会将相同信息写入 `events` 和 `undated_events` 数组。

示例输出中的记录形如：

```text
请求字段：request_id = demo-42
来源：worker.jsonl:1
原始日志位置：worker.jsonl:1
原始日志：{"timestamp":"2026-12-18T10:00:01Z", ...}
```

`--field` 可以显式选择字段；JSON 支持点号嵌套路径，普通文本支持 `key=value` 或 `key:value` 写法；字段值仍然是精确匹配。例如：

```sh
# 默认就是 request_id，也可以显式写出
./target/debug/logloom trace --request-id demo-42 --field request_id api.jsonl worker.jsonl

# 按 trace_id 追踪
./target/debug/logloom trace --request-id trace-42 --field trace_id api.jsonl worker.jsonl

# 按嵌套 JSON 字段 request.id 追踪
./target/debug/logloom trace --request-id nested-42 --field request.id api.jsonl worker.jsonl
```

没有命中时，文本输出会显示“没有找到字段和值都精确匹配的记录”；`--json` 仍会返回空的 `events` 和 `undated_events` 数组。

仓库还提供了一个包含 JSONL 和普通文本日志的可直接运行示例：[examples/trace_timeline/README.md](examples/trace_timeline/README.md)。从仓库根目录执行：

```sh
cargo build --locked
./target/debug/logloom trace \
  --request-id trace-demo-42 \
  --field trace_id \
  examples/trace_timeline/gateway.jsonl \
  examples/trace_timeline/worker.log \
  examples/trace_timeline/payments.jsonl
```

该示例应精确命中 7 条记录，其中 6 条有可识别时间、1 条单独列在无时间记录中。带时间的记录按时间升序排列；相同时间戳时保持显式输入文件顺序和原始行号的稳定顺序。最早和最晚时间为 `2026-12-22T09:00:03Z` 与 `2026-12-22T09:00:10Z`，观测时间跨度为 7 秒；相似编号 `trace-demo-420` 不会被匹配。使用 `--json` 时可在 `events`、`undated_events` 和 `observed_time_span` 中查看这些结果，并保留每条记录的 `source`、`line_number` 和 `raw`。

### 导出离线请求追踪 HTML

`trace --html <路径>` 可将匹配到的请求轨迹导出为独立 HTML 文件，不需要启动 Logloom 网页工作台或连接网络即可查看。`--json` 与 `--html` 互斥：前者适合脚本处理，后者适合离线查看。下面创建两份包含相同 `request_id` 的合成日志：

```sh
cat > api.jsonl <<'LOG'
{"timestamp":"2026-12-18T10:00:02Z","level":"INFO","request_id":"html-demo-42","message":"API 收到请求"}
LOG
cat > worker.jsonl <<'LOG'
{"timestamp":"2026-12-18T10:00:03Z","level":"INFO","request_id":"html-demo-42","message":"worker 完成处理"}
LOG
```

使用下面的命令正式导出：

```sh
logloom trace --request-id html-demo-42 --html ./html-demo-42.html ./api.jsonl ./worker.jsonl
```

导出完成后，在文件管理器中双击 `html-demo-42.html`，或在浏览器中选择“打开文件”并选中该文件，即可离线查看请求时间线和日志详情。可以将 HTML 文件复制到不联网的电脑上查看；无需启动本地服务，也不会向远程服务发送日志。

HTML 会包含匹配的日志内容和来源信息，因此应按原始日志的敏感级别妥善保管。导出前请确认输入日志已脱敏，只分享确有需要的报告，并避免将包含凭据、个人信息或内部路径的 HTML 提交到代码仓库或发送给未授权人员。

串联多个文件中的请求轨迹

网页入口是工作台结果页的“按请求编号查看跨文件轨迹”面板，可查询当前已载入的日志。输入 `request_id` 或 `trace_id` 后可选择自动匹配或指定编号类型，也可填写文本提取正则；日志结果中的 JSON 请求标识也可以直接打开关联轨迹。每条轨迹记录会显示服务名（从 `service` 或 `service.name` 字段读取）、级别、时间戳、来源和原始行号，可展开原始日志并跳回原文件查看上下文。查询成功后可导出 Markdown，导出内容同样保留服务名、级别、时间、来源行号及原始日志。

命令行 `request-trail` 可查询指定的一个或多个文件，并输出文本或 JSON。它与上文的 `trace` 命令不同：`trace` 可生成独立 HTML 报告，`request-trail` 用于终端查询和结构化 JSON 输出。以下示例使用仓库中的样例日志：

```sh
logloom request-trail demo-order-205 examples/request_timeline/gateway.jsonl examples/request_timeline/orders.log examples/request_timeline/payments.jsonl
logloom request-trail trace-17 ./api.log ./jobs.log --kind trace_id --json
logloom request-trail trace-17 ./api.log ./jobs.log \
  --pattern 'trace[=: ]+([A-Za-z0-9-]+)'
```

`request-trail` 按编号精确匹配。默认同时查找请求 ID 和追踪 ID，可以用 `--kind request_id` 或 `--kind trace_id` 限定类型。对使用自定义字段的日志，可用 `--field` 指定字段名；JSON 嵌套字段使用点号路径，普通文本也支持 `key=value` 或 `key:value` 写法。字段和值均精确匹配，`--field` 不能与 `--kind` 或 `--pattern` 同时使用。`--json` 输出包含事件及来源行号的 JSON。

以下示例在两个文件中使用嵌套 JSON 字段 `context.requestId`，并跨文件查询同一编号：

```sh
cat > api.jsonl <<'LOG'
{"timestamp":"2026-12-10T10:00:01Z","context":{"requestId":"custom-42"},"message":"API 收到请求"}
LOG
cat > worker.jsonl <<'LOG'
{"timestamp":"2026-12-10T10:00:02Z","context":{"requestId":"custom-42"},"message":"worker 完成处理"}
LOG
logloom request-trail custom-42 ./api.jsonl ./worker.jsonl --field context.requestId
```

#### 导出请求时间线为 Markdown

`timeline` 命令可将指定请求的匹配日志整理为 Markdown 文件。用 `--request-id` 指定请求编号，使用可重复的 `--input` 指定一个或多个日志文件或目录（目录会递归读取），再用 `--output` 指定报告路径：

```sh
logloom timeline --request-id req-42 --input ./api.log --input ./worker-logs --output ./req-42-timeline.md
```

下面的完整示例会创建两份日志，查询 `req-demo-42`，并把报告写入当前目录下的 `timeline-demo/req-demo-42.md`。命令可从仓库根目录直接复制运行：

```sh
rm -rf timeline-demo
mkdir -p timeline-demo/workers

cat > timeline-demo/api.jsonl <<'LOG'
{"timestamp":"2026-12-18T10:00:03Z","level":"INFO","request_id":"req-demo-42","message":"API 返回响应"}
{"timestamp":"2026-12-18T10:00:01Z","level":"INFO","request_id":"req-demo-42","message":"API 收到请求"}
LOG

cat > timeline-demo/workers/worker.jsonl <<'LOG'
{"timestamp":"2026-12-18T10:00:02Z","level":"INFO","context":{"request_id":"req-demo-42"},"message":"worker 开始处理"}
{"level":"WARN","trace_id":"req-demo-42","message":"worker 重新入队"}
LOG

logloom timeline \
  --request-id req-demo-42 \
  --input timeline-demo/api.jsonl \
  --input timeline-demo/workers \
  --output timeline-demo/req-demo-42.md
cat timeline-demo/req-demo-42.md
```

终端会显示导出条数和文件路径：

```text
请求时间线已导出（4 条）：timeline-demo/req-demo-42.md
```

生成的 Markdown 包含请求编号、事件时间、来源路径、原始行号和完整原始日志。示例内容如下，第二条日志的嵌套 `context.request_id` 以及第四条日志的 `trace_id` 也会被识别：

```markdown
# Request timeline

Request ID: req-demo-42

## Events

### Event 1

- Timestamp: 2026-12-18T10:00:01Z
- Source path: timeline-demo/api.jsonl
- Line number: 2
- Raw log line:

```text
{"timestamp":"2026-12-18T10:00:01Z","level":"INFO","request_id":"req-demo-42","message":"API 收到请求"}
```

### Event 2

- Timestamp: 2026-12-18T10:00:02Z
- Source path: timeline-demo/workers/worker.jsonl
- Line number: 1
- Raw log line:

```text
{"timestamp":"2026-12-18T10:00:02Z","level":"INFO","context":{"request_id":"req-demo-42"},"message":"worker 开始处理"}
```

### Event 3

- Timestamp: 2026-12-18T10:00:03Z
- Source path: timeline-demo/api.jsonl
- Line number: 1
- Raw log line:

```text
{"timestamp":"2026-12-18T10:00:03Z","level":"INFO","request_id":"req-demo-42","message":"API 返回响应"}
```

### Event 4

- Timestamp: [no timestamp]
- Source path: timeline-demo/workers/worker.jsonl
- Line number: 2
- Raw log line:

```text
{"level":"WARN","trace_id":"req-demo-42","message":"worker 重新入队"}
```
```

省略 `--kind` 时，命令会按相同的完整值同时匹配 `request_id` 和 `trace_id`；指定 `--kind request_id` 或 `--kind trace_id` 后只匹配对应类型。JSON 对象中的这两个字段会递归识别，普通文本也支持明确的键值写法，例如 `request_id=req-42`、`trace_id=trace-17`、`request=req-42`、`trace=trace-17` 和 `req_id: req-42`。匹配值是完整字符串，`req-42` 不会命中 `req-420`。重复匹配记录会全部保留。

可解析时间的事件按时间升序排列，同一时间的记录保持输入文件顺序和原始行号。没有可解析时间的事件仍会保留在结果末尾，并在 Markdown 中标记为 `[no timestamp]`。每个事件的 `Source path` 和 `Line number` 指向原始日志位置，`Raw log line` 保留完整原文。没有匹配项时仍会生成仅含请求编号和空 `Events` 区域的 Markdown 文件，命令行会报告导出 `0` 条。

网页工作台也可查询当前已载入日志中的请求时间线：在“按请求编号查看跨文件轨迹”中输入编号，可选择自动匹配或指定 `request_id` / `trace_id`，也可提供文本提取正则。查询结果按时间排列，并显示服务名、级别、来源、原始行号和原始内容；未识别时间的事件单独展示。查询成功后点击“导出 Markdown”，可下载包含这些事件及无时间记录的轨迹。无匹配时页面会显示未找到记录，并隐藏导出按钮。

#### 适用的日志格式

- JSONL 每行包含一个 JSON 对象，使用 `request_id` 或 `trace_id` 字段标识请求。嵌套对象中的同名字段也会识别，例如 `context.request_id`。
- 普通文本用键值标注编号，例如 `request_id=req-42`、`trace_id=trace-17`、`request=req-42`、`trace=trace-17` 或 `req_id: req-42`。
- 可用 `--pattern` 从原始行提取非标准写法中的编号。正则的第一捕获组有匹配时取其内容，否则取整段匹配。使用此选项时省略 `--kind`。

有可解析时间戳的匹配事件按时间升序排列。同一时间戳的记录按显式输入文件顺序及原始行号排列。从第二条有时间的事件起，每条显示与上一条有时间事件的间隔。缺少可解析时间的记录单独列在“无可识别时间的记录”部分。观测时间跨度只取最早与最晚可识别时间戳之差。解读事件先后或请求耗时时，还需要考虑日志覆盖范围和各来源的时钟差。网页“导出 Markdown”会导出当前编号的时间线，保留事件时间、服务名、来源行号、级别、原始日志及无时间记录。

用真实 CLI 和本机 Chromium 验证跨文件查询、排序及网页下载导出（需安装 Python Playwright，并使用已有 Chromium）：

```sh
python3 scripts/smoke_request_timeline.py
```

命令行跨文件时间线可用以下脚本验证；自定义字段匹配及 `--field` 与其他选择器的互斥规则可运行对应集成测试：

```sh
bash scripts/smoke_request_timeline.sh
cargo test --test request_trail_smoke
```

查看指定来源和行号的上下文

```sh
logloom context --file ./app.log --line 42 --before 10 --after 10
```

查看异常堆栈并按摘要过滤

```sh
logloom stacktraces ./worker.log
logloom stacktraces ./app.log --summary 'ValueError: invalid input' --json
```

`compare` 将第一个文件作为基线、第二个文件作为新运行，按日志级别和归一化后的消息比较。可用 `--level` 只比较指定级别；例如下面的命令只比较错误日志：

```sh
logloom compare ./release-before.log ./release-after.log --level error
logloom compare ./release-before.log ./release-after.log --no-normalize --json
```

结果中的“新增”表示错误组只出现在第二份日志中；“移除”表示只出现在第一份日志中；“持续”表示同一错误组在两份日志中都存在。默认会归一化常见时间戳和 `request_id`、`trace_id` 等请求编号，同时保留其他数字；需要逐字比较时使用 `--no-normalize`。在仓库根目录也可以用内置样例直接运行：`cargo run -- compare examples/log_compare/before.log examples/log_compare/after.log --level error`。

## 书签和已保存搜索

### 收藏命中日志并回看

在日志分析结果中，点击日志行上的“收藏”即可将该命中加入排查线索；已收藏的行显示“已收藏”，再次点击可取消收藏。取消收藏只移除书签，不会修改或删除原日志。也可以给线索添加或编辑排查备注。

点击页面标题旁或左侧导航中的“排查线索”即可打开书签列表。列表可按备注或日志内容、来源文件和级别筛选；每条线索都可以展开上下文、返回原日志位置、编辑备注或移除收藏。

书签会保存来源文件路径（标准输入显示为 `stdin`）、从 1 开始的原始行号、时间、级别、消息、原始日志内容，以及收藏时的前后文快照。因此即使搜索条件、结果分页或实时结果变化，线索仍指向原文件中的同一行；即使之后无法读取来源文件，已保存的原始内容仍保留在书签中。书签按来源和原始行号识别，同一行重复收藏不会生成重复条目。

在排查线索页可按关键词、来源文件和级别筛选线索，再点击“导出 JSON”，下载当前筛选结果。JSON 保留完整书签信息，包括来源、原始行号、原始日志、备注和上下文；文件由浏览器在本机生成并下载，不会上传日志或书签。

书签默认保存在工作台启动时的当前目录下 `.logloom-bookmarks.json`，网页和 CLI 都可通过 `LOGLOOM_BOOKMARKS` 指定存储文件；CLI 的 `--store` 也可指定文件。CLI 可查询书签，也可将筛选结果导出为 JSON 文件：

```sh
logloom bookmarks
logloom bookmarks --file ./app.log --query 数据库
logloom bookmarks --level ERROR --json
logloom bookmarks --file ./app.log --query 数据库 --output ./bookmarks.json
```

网页中的“保存当前搜索”会记录关键词、级别和来源。点击已保存的搜索会在当前已载入的日志中恢复这三项条件并重新搜索，同时清空开始时间、结束时间、JSON 字段和字段值筛选。可以在网页中重命名或删除搜索，名称必须非空且唯一，删除前会要求确认。

CLI 的 `saved-searches save` 同样保存关键词、级别和来源。使用 `list` 查看搜索，`run` 执行搜索，`rename` 重命名，`delete` 删除。命令支持通过名称或 ID 引用搜索，`list --json` 会以 JSON 输出。保存了来源的搜索会自动读取对应日志文件；没有来源时，执行命令需要在名称或 ID 后提供一个或多个日志文件。

已保存搜索默认使用进程当前工作目录中的 `.logloom-saved-searches.json`。网页和 CLI 都可以用 `LOGLOOM_SAVED_SEARCHES` 指定存储文件，CLI 还可以用 `--store <文件>` 为单条命令指定文件，该选项会覆盖环境变量。下面的例子使用仓库中的日志样例，重跑时会自动读取指定来源并命中第 6 行：

```sh
export LOGLOOM_SAVED_SEARCHES=./saved-searches.json

logloom saved-searches save '数据库连接池错误' \
  --query '数据库连接池耗尽' \
  --level ERROR \
  --source ./tests/fixtures/release-failure.jsonl
logloom saved-searches list
logloom saved-searches run '数据库连接池错误'
logloom saved-searches rename '数据库连接池错误' '连接池错误'
logloom saved-searches run '连接池错误'
logloom saved-searches delete '连接池错误'
```

## 示例和验证

### 用本地合成日志查询请求时间线

将 `logloom` 放在 `PATH` 中即可复制运行下面的代码块。示例在本机临时目录创建 JSONL 日志和普通文本日志，然后用两个命令查询同一个请求编号。

```sh
tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/logloom-request-demo.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

cat >"$tmp_dir/api.jsonl" <<'LOG'
{"timestamp":"2026-12-15T10:00:02Z","level":"INFO","request_id":"req-demo-17","message":"API 收到请求"}
{"timestamp":"2026-12-15T10:00:03Z","level":"INFO","request_id":"req-demo-170","message":"相似编号，不属于本次请求"}
{"timestamp":"2026-12-15T10:00:04Z","level":"INFO","message":"正文仅提到 req-demo-17"}
LOG
cat >"$tmp_dir/worker.log" <<'LOG'
2026-12-15T10:00:01Z level=INFO service=worker request_id=req-demo-17 message="worker 开始处理"
level=WARN service=worker request_id=req-demo-17 message="没有时间戳的记录"
LOG

logloom trace --request-id req-demo-17 --field request_id \
  "$tmp_dir/api.jsonl" "$tmp_dir/worker.log"
logloom request-trail req-demo-17 \
  "$tmp_dir/api.jsonl" "$tmp_dir/worker.log" --kind request_id
```

两条命令都先显示 `worker.log:1`，再显示 `api.jsonl:1`，随后单独列出 `worker.log:2` 的无时间记录。每条匹配记录都保留来源、原始行号和原始日志。

在同一个 shell 中运行下面的命令，打开本机工作台并载入同一组文件。

```sh
logloom "$tmp_dir/api.jsonl" "$tmp_dir/worker.log"
```

1. 展开“按请求编号查看跨文件轨迹”面板。
2. 输入 `req-demo-17`，将编号类型选为“请求 ID”，然后点击“查询轨迹”。
3. 检查结果中的来源和行号是否与命令行查询一致。轨迹只匹配标识字段的精确值，`api.jsonl` 中的另外两条记录应被排除。
4. 在任一结果中展开“原始日志”，或点击“查看原日志上下文”定位到对应来源和行号，并查看该行附近的原始日志。

也可以直接点击 JSON 日志行旁的“上下文”入口，查看当前已载入日志中具有相同 JSON 标识字段和值的记录；“返回搜索结果”会恢复先前的搜索结果和滚动位置。此上下文视图不包含仅在普通文本中出现的键值标识；若要检索这类记录，请使用上面的手动轨迹查询。

### 从错误日志打开跨文件请求上下文

在仓库根目录复制运行下面的命令。它会在系统临时目录创建两份 JSONL 日志，构建 release 版本并启动本机工作台。日志由本机读取和处理，不会主动上传。工作台绑定 `127.0.0.1`，终端会打印可在本机浏览器打开的地址。

```sh
tmp_dir=$(mktemp -d "${TMPDIR:-/tmp}/logloom-error-context.XXXXXX")
trap 'rm -rf -- "$tmp_dir"' EXIT

cat >"$tmp_dir/api.jsonl" <<'LOG'
{"timestamp":"2026-12-16T10:00:04Z","level":"INFO","request_id":"req-error-demo-42","trace_id":"trace-error-demo-a91f","message":"API_REQUEST_COMPLETED"}
{"timestamp":"2026-12-16T10:00:01Z","level":"ERROR","request_id":"req-error-demo-42","trace_id":"trace-error-demo-a91f","message":"DEMO_ERROR_ANCHOR database timeout"}
{"timestamp":"2026-12-16T10:00:05Z","level":"INFO","request_id":"req-error-demo-420","trace_id":"trace-error-demo-a91f0","message":"NEAR_MATCH_MUST_NOT_APPEAR"}
{"level":"ERROR","message":"DEMO_ERROR_WITHOUT_ID no request fields"}
LOG

cat >"$tmp_dir/worker.jsonl" <<'LOG'
{"timestamp":"2026-12-16T10:00:02Z","level":"INFO","request_id":"req-error-demo-42","trace_id":"trace-error-demo-a91f","message":"WORKER_REQUEST_STARTED"}
{"level":"WARN","request_id":"req-error-demo-42","trace_id":"trace-error-demo-a91f","message":"WORKER_REQUEST_RETRIED"}
{"timestamp":"2026-12-16T10:00:06Z","level":"INFO","request_id":"req-error-demo-420","trace_id":"trace-error-demo-a91f0","message":"WORKER_NEAR_MATCH_MUST_NOT_APPEAR"}
LOG

cargo build --release --locked
target/release/logloom "$tmp_dir/api.jsonl" "$tmp_dir/worker.jsonl" --no-open
```

在浏览器打开终端打印的地址，在“搜索日志内容”中输入 `DEMO_ERROR_ANCHOR`，展开命中详情，再点击“查看 request_id 上下文”或“查看 trace_id 上下文”。上下文只查找本次启动时载入的 `api.jsonl` 和 `worker.jsonl`，并按 JSON 标识字段的类型和值精确匹配。每条记录显示来源、原始行号和完整原始日志。时间戳记录按时间排序，即使 `api.jsonl` 第 1 行的时间晚于第 2 行。预期有时间记录按 API 第 2 行、worker 第 1 行、API 第 1 行的顺序显示，`worker.jsonl` 第 2 行因没有时间戳而单独列出。近似编号 `req-error-demo-420` 和 `trace-error-demo-a91f0` 不会混入。`api.jsonl` 第 4 行是没有 JSON 请求标识的错误记录，因此没有请求上下文入口。

完成后按 `Ctrl-C` 停止工作台，临时目录会随 shell 退出时删除。

### 用两份完整合成日志验证请求编号上下文

以下两个文件是本地合成数据，不含真实请求或凭据。它们也作为可复跑样例保存在 `examples/request_log_trail/`。

`examples/request_log_trail/api.jsonl`：

```jsonl
{"timestamp":"2026-12-16T10:00:04Z","level":"INFO","request_id":"req-demo-20261216-17","trace_id":"trace-demo-20261216-9f31","message":"REQUEST_CONTEXT_ANCHOR API completed"}
{"timestamp":"2026-12-16T10:00:01Z","level":"INFO","request_id":"req-demo-20261216-17","message":"API_REQUEST_EARLIER request accepted"}
{"timestamp":"2026-12-16T10:00:05Z","level":"INFO","request_id":"req-demo-20261216-170","trace_id":"trace-demo-20261216-9f310","message":"NEAR_MATCH_MUST_NOT_APPEAR"}
{"timestamp":"2026-12-16T10:00:06Z","level":"INFO","message":"TEXT_ONLY_MARKER mentions req-demo-20261216-17 and trace-demo-20261216-9f31 without identifier fields"}
{"level":"WARN","request_id":"req-demo-20261216-17","trace_id":"trace-demo-20261216-9f31","message":"API_UNDATED_RECORD waiting for retry"}
{"timestamp":"2026-12-16T10:00:03Z","level":"INFO","trace_id":"trace-demo-20261216-9f31","message":"API_TRACE_ONLY span exported"}
{"level":"INFO","request_id":"req-demo-undated-42","message":"UNDATED_ONLY_ANCHOR api queued"}
```

`examples/request_log_trail/worker.jsonl`：

```jsonl
{"timestamp":"2026-12-16T10:00:02Z","level":"INFO","request_id":"req-demo-20261216-17","message":"WORKER_REQUEST_STARTED job claimed"}
{"timestamp":"2026-12-16T10:00:03Z","level":"WARN","request_id":"req-demo-20261216-17","message":"WORKER_REQUEST_RETRIED database busy"}
{"level":"INFO","request_id":"req-demo-20261216-17","message":"WORKER_UNDATED_RECORD awaiting scheduler"}
{"timestamp":"2026-12-16T10:00:07Z","level":"INFO","request_id":"req-demo-20261216-170","message":"WORKER_NEAR_MATCH_MUST_NOT_APPEAR"}
{"timestamp":"2026-12-16T10:00:02Z","level":"INFO","trace_id":"trace-demo-20261216-9f31","message":"WORKER_TRACE_STARTED span opened"}
{"level":"INFO","trace_id":"trace-demo-20261216-9f31","message":"WORKER_TRACE_UNDATED span flushed"}
{"level":"INFO","request_id":"req-demo-undated-42","message":"UNDATED_ONLY_WORKER queued for retry"}
```

手动操作示例：

1. 在仓库根目录运行 `target/release/logloom examples/request_log_trail/api.jsonl examples/request_log_trail/worker.jsonl --no-open`，然后在浏览器打开终端打印的本机地址。
2. 搜索 `REQUEST_CONTEXT_ANCHOR` 并展开命中详情。详情中会显示完整的 `request_id=req-demo-20261216-17`、`trace_id=trace-demo-20261216-9f31` 字段值及对应的上下文按钮；点击“查看 request_id 上下文”或“查看 trace_id 上下文”。
3. `request_id` 上下文应精确显示 6 条记录：按时间为 API 第 2 行、worker 第 1 和第 2 行、API 第 1 行；无时间记录另列为 API 第 5 行、worker 第 3 行。`trace_id` 上下文应显示 5 条记录：按时间为 worker 第 5 行、API 第 6 行、API 第 1 行；无时间记录另列为 API 第 5 行、worker 第 6 行。每条记录显示来源、原始行号和原始 JSONL。
4. `req-demo-20261216-170` 和 `trace-demo-20261216-9f310` 是相似但不同的完整编号，不会混入结果。API 第 4 行只在普通 `message` 文本里提到两个编号，不会生成上下文入口，也不会自动关联。
5. 点击“返回搜索结果”会关闭上下文并恢复原搜索命中及其滚动位置。

可复跑真实 Chromium 浏览器 smoke（需要 Python Playwright 和 Chromium）：

```sh
python3 -m pip install playwright
python3 -m playwright install chromium
cargo build --release
bash scripts/smoke_request_log_trail.sh
```

实际运行结果：

```text
真实 Chromium 验证通过：request_id/trace_id 精确跨文件关联、排序、原文和返回命中位置。
覆盖无时间排序说明、相似编号排除及普通文本不自动关联。
```

以下截图由上述本机浏览器 smoke 生成，使用的日志和编号均为本节展示的合成数据：

![request_id 跨文件上下文，含来源、原始行号和原文](examples/request_log_trail/screenshots/request-id-context.png)

![trace_id 跨文件上下文，含来源、原始行号和原文](examples/request_log_trail/screenshots/trace-id-context.png)

![无时间记录的排序说明](examples/request_log_trail/screenshots/undated-context.png)

![返回到原搜索命中位置](examples/request_log_trail/screenshots/returned-search-hit.png)

![普通文本中的编号不会自动生成关联入口](examples/request_log_trail/screenshots/ordinary-text-only.png)

要用真实 CLI 和本机 Chromium 自动核对跨文件顺序、精确编号匹配、字段选择及原文展开，并保存截图到 `$TMPDIR` 下，需预先安装 Python Playwright 和 Chromium，然后运行：

```sh
python3 scripts/smoke_request_timeline.py
```

请求时间线示例使用仓库中脱敏的日志文件

```sh
cargo build --release
python3 examples/request_timeline/run_demo.py
```

也可以直接载入示例

```sh
target/release/logloom \
  examples/request_timeline/gateway.jsonl \
  examples/request_timeline/orders.log \
  examples/request_timeline/payments.jsonl
```

错误分组截图位于以下路径

![错误日志分组面板](examples/error_groups/screenshots/error-groups.png)

![错误分组对应的原始日志上下文](examples/error_groups/screenshots/error-groups-context.png)

运行错误分组和时间峰值导航烟雾测试需要 Rust、Python 3、Playwright for Python 及 Chromium

```sh
python3 -m pip install playwright
python3 -m playwright install chromium
cargo build --release --bin logloom
python3 scripts/smoke_error_groups.py \
  --screenshots-dir examples/error_groups/screenshots
bash scripts/smoke_time_spike_navigation.sh
```

## 数据与隐私

Logloom 在本机读取日志，并通过回环地址提供网页工作台，不会主动将日志发送到远程服务。书签和已保存搜索是本地 JSON 文件，可以使用环境变量指定存储位置。导出的报告和数据文件由命令调用方写入指定路径。

## 开发与验证

以下命令可在本地逐项运行，覆盖格式检查、测试、Clippy、发布构建和主要冒烟检查：

```sh
cargo fmt --check
cargo test
cargo clippy -- -D warnings
cargo build --release
python3 scripts/smoke_error_clusters.py --bin target/release/logloom
python3 scripts/smoke_error_diff.py --bin target/release/logloom
python3 scripts/smoke_logloom_error_pattern_diff.py --bin target/release/logloom
python3 scripts/smoke_request_trace.py target/release/logloom
python3 scripts/smoke_log_incident_brief.py target/release/logloom
python3 scripts/smoke_log_field_filter.py target/release/logloom
bash scripts/smoke_error_context_view.sh target/release/logloom
bash scripts/smoke_error_context_export.sh target/release/logloom
bash scripts/smoke_stacktrace_grouping.sh target/release/logloom
python3 scripts/smoke_log_query_recovery.py target/release/logloom
sh scripts/smoke_error_timeline.sh target/release/logloom
bash scripts/smoke_field_stats.sh target/release/logloom
python3 scripts/smoke_live_log_follow.py target/release/logloom
bash scripts/smoke_log_bookmarks.sh
bash scripts/smoke_request_timeline.sh
bash scripts/smoke_event_timeline.sh
python3 scripts/smoke_log_context.py target/release/logloom
bash scripts/smoke_result_context.sh
bash scripts/smoke_filtered_log_export.sh
bash scripts/smoke_log_range_export.sh target/release/logloom
python3 scripts/smoke_filtered_log_csv_export.py target/release/logloom
python3 scripts/smoke_error_summary.py target/release/logloom
bash scripts/smoke_log_filter_report.sh target/release/logloom
bash scripts/smoke_error_trend_report.sh target/release/logloom
python3 scripts/smoke_error_time_peaks.py --binary target/release/logloom
bash tests/e2e.sh target/release/logloom
```

`smoke_error_diff.py` 使用临时日志和真实 CLI 验证五类错误组变化、来源行号、JSON 稳定性、空日志与无法识别级别提示、双侧读取错误及输入文件不变。`smoke_logloom_error_pattern_diff.py` 使用仓内脱敏样例，通过正式 CLI 核对新增 `PaymentError` 及 `examples/error-diff/after.jsonl:7` 来源位置。`smoke_stacktrace_grouping.sh` 使用临时日志验证多行堆栈完整显示、原始行号、普通日志排除、筛选、标准输入和无匹配提示。`smoke_error_context_export.sh` 验证错误上下文导出文件、默认标准输出、上下文边界、命中标记、原始来源及行号。`smoke_log_context.py` 验证多文件上下文边界、命中标记、原始来源与行号、JSONL 和 Markdown 导出，并确认输入日志未被修改；筛选导出烟测验证筛选结果、字段转义、原始顺序及无命中结果。`tests/e2e.sh` 会在临时目录中验证真实 CLI 和本地工作台的 HTTP 行为。

### 验证关键词与上下文查询烟测

可运行以下烟测验证多词关键词查询、命中行前后文及无匹配提示。脚本先执行 `cargo build --locked`，再在临时目录创建合成日志并调用 `error-context`；它只验证查询行为，不会自动修复或改写已有日志：

```sh
python3 scripts/smoke_logloom_ci_recovery.py
```

默认使用 `target/debug/logloom`（或 `CARGO_TARGET_DIR` 对应目录下的 debug 二进制）。也可以传入二进制路径，或通过 `LOGLOOM_BINARY` / `LOGLOOM_BIN` 指定：

```sh
LOGLOOM_BIN=/path/to/logloom python3 scripts/smoke_logloom_ci_recovery.py
```

### 验证筛选命中上下文

已安装 Python Playwright 和 Chromium 时，从仓库根目录运行以下命令，验证 CLI 和网页中的匹配行及前后文：

```sh
cargo build --locked
python3 scripts/smoke_match_context.py --bin target/debug/logloom
```

### 验证 Markdown 诊断摘录

在已安装 Python Playwright 且有可用 Chromium 的环境中，从仓库根目录运行以下命令，验证命令行摘录和网页下载。

```sh
cargo build --locked && python3 scripts/smoke_log_context_excerpt.py
```

可通过 `BROWSER` 指定现有 Chromium 的可执行文件路径。运行脚本时追加 `--artifact-dir tests/acceptance/log-context-excerpt/` 可保留生成的摘录和页面截图。
