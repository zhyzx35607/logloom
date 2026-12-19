# Logloom

Logloom 是一个本地优先的日志排查工作台。它从命令行读取普通文本或 JSONL 日志，在本机启动网页界面，提供搜索、筛选、上下文查看、请求追踪和结果导出。日志内容在本机读取和处理，不需要上传到云端。

## 功能概览

- 按关键词、级别、来源、时间范围和 JSON 字段组合筛选日志。
- 查看级别统计、时间分布、错误分组和异常堆栈。
- 按时间窗口生成事件时间线，支持筛选、收藏线索以及 Markdown 或 JSON 导出。
- 按完整错误消息精确排行，保留消息中的数字等动态内容，并可跳转查看原始上下文。
- 展开命中行的前后文，并保留来源文件和原始行号。
- 跟随文件追加内容，按当前筛选实时查看新增日志，也可以从标准输入接收持续日志。
- 通过 `request_id` 或 `trace_id` 串联跨文件请求轨迹。
- 比较两次运行的日志，收藏命中线索、添加备注并导出 JSON，也可保存常用搜索。
- 导出带上下文的 Markdown 诊断报告，或导出 JSONL 和 CSV 数据。

## 安装与快速开始

需要 Rust 工具链和 Cargo；运行仓库内的冒烟验证还需要 Python 3。若尚未安装 Rust，可按照 [rustup 安装指南](https://rustup.rs/) 安装。

从源码安装命令行程序

```sh
git clone https://github.com/zhyzx35607/logloom.git
cd logloom
cargo install --path .
```

安装完成后，一条命令即可打开日志

```sh
logloom ./app.log
```

从源码冷启动并验证命令行查询时，可在仓库根目录复制运行以下命令。冒烟脚本会自行在系统临时目录生成示例日志，不读取或修改你的日志文件：

```sh
cargo build --locked
python3 scripts/smoke_log_query_recovery.py target/debug/logloom
```

验证通过后，可对自己的日志执行关键词查询；结果会显示来源路径、原始行号和完整原始记录：

```sh
target/debug/logloom ./app.log --query '数据库 连接失败'
```

不带筛选参数时，命令会启动本机网页工作台并尝试打开浏览器。要直接查看命令行筛选结果，可指定级别或时间范围：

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

在尚未安装 Logloom 的机器上，可复制以下命令克隆仓库、构建程序并启动网页工作台。需要预先安装 Rust 工具链和 Cargo：

```sh
git clone https://github.com/zhyzx35607/logloom.git
cd logloom
cargo build --release --locked
./target/release/logloom examples/request_timeline/gateway.jsonl examples/request_timeline/orders.log examples/request_timeline/payments.jsonl
```

程序会载入三个样例日志并启动本机工作台；终端会打印访问地址。

常用启动方式

```sh
# 启动服务但不自动打开浏览器
logloom ./app.log --no-open

# 一次载入多个来源
logloom ./api.log ./worker.jsonl

# 从标准输入载入日志
cat ./app.log | logloom -
docker logs -f my-service 2>&1 | logloom -

# 跟随文件末尾新增加的内容
logloom --follow ./app.log ./worker.log

# 载入并验证索引、搜索、筛选和堆栈事件，然后退出
logloom --check ./app.log
```

工作台默认绑定本机回环地址。终端会打印访问地址，浏览器没有自动打开时可以复制该地址访问。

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

实时查看由“输入端持续接收”和“网页端轮询展示”两部分组成。启动工作台后，文件会先载入当前内容；后台随后约每 400 毫秒检查文件是否有追加内容，只把已经写完整换行的记录加入索引。网页开始实时追踪后，约每 1.2 秒通过 `/api/tail` 查询新增记录。文件被截断后会从头读取，来源和原始行号仍会保留在结果中。

常用启动方式

```sh
# 同时跟随多个文件，打开网页后自动开始实时追踪
logloom --follow ./app.log ./worker.log

# 不自动打开浏览器，复制终端打印的地址到浏览器
logloom --follow --no-open ./app.log

# 跟随持续写入标准输入的容器日志，来源名称为 stdin
docker logs -f my-service 2>&1 | logloom -
```

打开网页后，可以先设置关键词、级别、来源、时间范围和 JSON 字段筛选，再点击“开始实时追踪”。之后到达的新记录会按当前筛选条件判断，匹配记录会追加到结果区；实时结果最多保留最近 200 条。点击“暂停”只暂停页面展示，工作台仍会接收并缓存新日志；点击“继续”会批量显示缓存记录。“跟随最新”开启时，新增结果会自动滚动到列表底部。

`--follow` 和网页上的“开始实时追踪”不是同一个开关：`--follow` 会让启动地址带上 `?follow=1`，网页加载后自动开启实时轮询；网页按钮则可以在工作台运行期间随时开始或停止展示轮询。即使不使用 `--follow`，启动工作台时文件追加读取和标准输入读取也会在后台运行。

若只想在终端查看文件新增内容，可使用独立的 `follow` 子命令（中文别名为 `实时跟随`）。它从启动时的文件末尾开始检查，只输出之后新增的完整日志行，不会输出文件已有内容；可用关键词和级别筛选，多个文件的筛选条件相同。输出包含来源路径、原始行号和原始内容。按 `Ctrl-C` 可停止跟随，日志文件不会被修改。

```sh
# 跟随一个文件，仅显示包含 timeout 的 ERROR 日志
logloom follow ./app.log --query timeout --level ERROR

# 同时跟随多个文件，并使用中文命令和选项别名
logloom 实时跟随 ./app.log ./worker.log --关键词 数据库 --级别 WARN

# 也可用 --file 显式指定文件，且可重复使用
logloom follow --file ./app.log --file ./worker.log --query timeout
```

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
| `--follow` | 让网页打开后自动开始实时追踪；文件追加读取仍由工作台后台处理 |
| `--no-open` | 启动工作台但不自动打开浏览器 |
| `--check` | 载入并验证后退出 |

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
| `follow`、`实时跟随` | 在终端跟随文件新增日志，可按关键词和级别筛选；按 `Ctrl-C` 停止 |
| `error-context`、`错误上下文` | 查看错误日志及其前后原文，可按关键词筛选 |
| `error-events`、`错误事件` | 将 Python、Java 堆栈和单行错误统一为可筛选事件 |
| `stacktraces` | 查看或以 JSON 汇总 Python 和 Java 异常堆栈 |
| `compare` | 比较两次运行的日志，可使用 `--no-normalize` 和 `--json` |
| `error-log-compare` | 对比发布前后两份错误日志，显示时间范围、记录数、分组变化、原始样例及未识别级别记录数 |
| `request` | 按字段和值精确查找跨文件请求记录，也支持递归读取目录 |
| `json-filter`、`JSON筛选` | 按 JSON 字段路径和值筛选，显示原始行号和日志内容 |
| `request-trail` | 汇总多个来源中的请求轨迹，可指定 `--kind`、`--pattern` 和 `--json` |
| `error-timeline` | 按时间窗口汇总错误日志，并保留原始记录位置 |
| `error-message-rank`、`错误消息排行` | 按完整错误消息精确统计错误次数，并保留原始记录位置 |
| `error-trend`、`错误趋势` | 按时间窗口统计错误数量变化，并排行常见错误消息 |
| `event-timeline` | 按时间窗口整理和筛选事件，导出 Markdown 或 JSON 时间线 |
| `context` | 按来源文件和行号查看前后文 |
| `diagnostic-export` | 生成带上下文的 Markdown 诊断报告 |
| `export` | 按筛选条件生成 JSONL 或 CSV |
| `error-summary` | 按规范化错误消息汇总多份日志，并输出 JSON、Markdown 或 HTML 报告 |
| `saved-searches` | 列出或执行已保存搜索 |
| `bookmarks` | 查询已保存的排查线索 |

所有子命令都支持 `--help`。命令也提供少量中文别名，例如 `实时跟随`、`错误上下文`、`错误趋势`、`错误摘要`、`请求轨迹`、`上下文`、`导出诊断` 和 `日志导出`。

### 错误上下文子命令用法

`error-context`（中文别名：`错误上下文`）在一个或多个日志文件中查找错误记录，并显示每条命中记录前后的原始日志行。输出保留来源和原始行号；命中行以 `>` 标记。

```text
logloom error-context <日志文件...> [--before N] [--after N] [--query TEXT]
```

| 参数 | 作用 |
| --- | --- |
| `<日志文件...>` | 必填；一个或多个普通文本或 JSONL 日志文件 |
| `--before N` | 每条命中记录前显示同一来源的 `N` 条日志 |
| `--after N` | 每条命中记录后显示同一来源的 `N` 条日志 |
| `--query TEXT` | 只保留包含指定文本的错误记录 |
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
logloom follow <日志文件...> [--file <日志文件>] [-q|--query <关键词>] [--level <级别>]
logloom 实时跟随 <日志文件...> [--文件 <日志文件>] [--关键词 <词>] [--级别 <级别>]
```

| 参数 | 作用 |
| --- | --- |
| `<日志文件...>` | 必填；跟随一个或多个日志文件，只查看启动后新增的完整行 |
| `--file`、`--文件` | 显式指定日志文件，可重复使用，也可与位置参数混合 |
| `-q`、`--query`、`--关键词` | 只显示包含关键词的新日志行 |
| `--level`、`--级别` | 只显示指定级别的新日志行，可与关键词筛选组合 |
| `-h`、`--help` | 显示用法和示例 |

```sh
logloom follow --file ./app.log --file ./worker.log --query timeout --level ERROR
```

跟随期间按 `Ctrl-C` 优雅停止；此操作不会修改日志文件。

## 错误分组摘要

`error-summary` 合并多份日志中的 `ERROR`、`FATAL` 和 `CRITICAL` 记录，按错误类型和规范化消息分组。请求编号等易变化的值会归一化。未加 `--share` 的 JSON 保留原有结构、完整 `entries` 和原文，Markdown 也保留原始记录；需要分享时，使用 `--format json --share` 或始终脱敏的 `--format html`。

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
| `--format json\|markdown\|html` | 选择 JSON、Markdown 或 HTML 报告格式 |
| `--share` | 将 JSON 改为脱敏共享报告；HTML 无需此项，与 Markdown 组合时报错 |
| `--output <路径>` | 可选；指定报告文件，省略时输出到标准输出 |
| `-h`、`--help` | 显示命令帮助 |

`--format json --share` 和 HTML 输出便于分享的脱敏报告：会尽量遮蔽可识别的密码、令牌、密钥、邮箱和 IPv4 地址，不包含完整 `entries`、`raw` 或解析后的 `fields`，并将来源缩减为文件名；每个分组最多列出 3 条脱敏消息样例，同时保留计数、出现时间和位置等摘要。脱敏基于模式匹配，无法保证覆盖所有敏感内容，分享前仍应人工检查报告。共享 JSON 包含 `total_entries`、`total_groups`、筛选条件和 `groups`；HTML 是可独立打开的静态中文报告，无需额外添加 `--share`。

不加 `--share` 的 JSON 保持旧版完整记录输出，适合需要 `entries` 的现有脚本。Markdown 报告列出筛选条件、首次与最近出现时间、分组计数，以及每条记录的来源、行号和原文。这两种原文报告可能包含敏感内容，不应视作脱敏报告直接分享；`--format markdown --share` 会明确报错，不会生成脱敏 Markdown。

无匹配时仍会生成零计数报告：JSON 的 `groups` 为空，HTML 和 Markdown 显示没有匹配错误的空状态。省略 `--output` 时，所选格式内容直接写到标准输出，便于管道处理。

从仓库根目录启动网页工作台并载入同一组样例：

```sh
logloom ./examples/error_groups/api.jsonl ./examples/error_groups/worker.jsonl
```

浏览器打开终端打印的本机地址后，在结果区的“错误日志”面板操作：

- 按需填写服务、错误级别、开始时间和结束时间，再点击“筛选错误分组”。服务精确匹配 `service` 或 `service.name`；错误级别可选全部、`ERROR`、`FATAL` 或 `CRITICAL`；时间输入使用浏览器本地时区，结束时间不能早于开始时间。
- 查看“当前分组条件”和“命中 N 组、M 条错误日志”。分组专用条件还会叠加上方日志搜索的关键词、级别、来源、时间和字段筛选；点击“重置分组条件”只清空分组专用条件，不清除上方搜索条件。
- 展开分组查看原始记录的来源、行号和内容；点击“查看前后原文”打开上下文，点击“筛选此组”将日志结果限制为该错误组。网页内的原文查看不等同于脱敏报告。
- 点击“下载 JSON 报告”或“下载 HTML 报告”，按当前已应用的条件导出脱敏共享报告，分别保存为 `logloom-error-groups.json` 或 `logloom-error-groups.html`。下载不包含完整原始记录；加载或导出过程中按钮暂时禁用。
- 没有匹配错误时显示零组、零条和空状态提示，可调整服务、级别或时间范围，或重置分组条件并检查上方搜索条件。零命中也能下载报告，用于记录此次筛选结果。

本机工作台的错误分组 API 也支持独立的服务、级别和时间筛选。`/api/error-groups` 返回分组数 `total_groups`、错误条目数 `total_entries`、筛选条件和各组原始记录，不能当作脱敏导出使用；`/api/error-groups/report` 始终导出脱敏共享 JSON 或 HTML 报告，不需要 CLI 的 `--share` 参数。报告接口接受 `format=json|html`（默认 JSON）以及 `group_service`、`group_level`、`group_from`、`group_to` 参数，仍需遵循前述分享前人工检查的提醒。下面将匹配条件下的报告保存为 HTML；请将地址中的端口替换为工作台启动时打印的端口：

```sh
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

`error-log-compare` 对比发布前、发布后的两份日志，展示两侧可识别的时间范围和记录数、错误分组变化、两侧原始样例及其来源行号，以及未识别级别的记录数。分组详情保留原始日志内容，方便复核差异；`--output` 写入可复核的 JSON 对比报告，`--json` 则以 JSON 格式输出。

```text
logloom error-log-compare <发布前日志> <发布后日志> [--json] [--output <报告路径>]
```

以下两份脱敏的合成日志可直接复制运行。样例包含两侧共有的数据库错误、发布后新增和发布前消失的错误，也包含重复错误及 Python 堆栈；时间戳为 UTC。

```sh
cat > /tmp/logloom-release-before.log <<'EOF'
2026-12-18T09:00:00Z INFO 服务启动
2026-12-18T09:01:00Z ERROR 数据库连接超时
2026-12-18T09:02:00Z ERROR 数据库连接超时
2026-12-18T09:03:00Z ERROR 旧版库存接口暂不可用
2026-12-18T09:04:00Z ERROR ValueError: 订单编号格式无效
Traceback (most recent call last):
  File "/app/order.py", line 10, in parse
    raise ValueError("订单编号格式无效")
ValueError: 订单编号格式无效
2026-12-18T09:05:00Z ERROR ValueError: 订单编号格式无效
Traceback (most recent call last):
  File "/app/order.py", line 10, in parse
    raise ValueError("订单编号格式无效")
ValueError: 订单编号格式无效
2026-12-18T09:06:00Z NOTICE 辅助探针状态正常
EOF

cat > /tmp/logloom-release-after.log <<'EOF'
2026-12-18T10:00:00Z INFO 服务启动
2026-12-18T10:01:00Z ERROR 数据库连接超时
2026-12-18T10:02:00Z ERROR 配置文件格式无效
2026-12-18T10:03:00Z ERROR ValueError: 订单编号格式无效
Traceback (most recent call last):
  File "/app/order.py", line 10, in parse
    raise ValueError("订单编号格式无效")
ValueError: 订单编号格式无效
2026-12-18T10:04:00Z NOTICE 辅助探针状态正常
EOF

logloom error-log-compare /tmp/logloom-release-before.log /tmp/logloom-release-after.log
logloom error-log-compare /tmp/logloom-release-before.log /tmp/logloom-release-after.log \
  --output /tmp/logloom-release-comparison.json
```

命令比较的是两份输入日志中观察到的记录差异，不据此计算错误率变化，也不把差异归因于发布因果。报告可能包含原始日志样例；公开分享前应检查并脱敏日志内容及报告。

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
- 请求标识可以点击“请求上下文”，请求轨迹面板查询成功后可以点击“导出文本”，下载包含时间、服务名、级别、来源、原始行号和原始内容的纯文本轨迹。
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

### 使用 `trace` 串联跨文件请求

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

### 导出离线请求追踪 HTML

`trace --html <路径>` 可将匹配到的请求轨迹导出为独立 HTML 文件，不需要启动 Logloom 网页工作台或连接网络即可查看。下面创建两份包含相同 `request_id` 的合成日志：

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

工作台结果页的“按请求编号查看跨文件轨迹”会查询当前已载入的日志。输入 `request_id` 或 `trace_id` 后可选择自动匹配或指定编号类型，也可填写文本提取正则；日志结果中的 JSON 请求标识也可以直接打开关联轨迹。每条轨迹记录会显示服务名（从 `service` 或 `service.name` 字段读取）、级别、时间戳、来源和原始行号，可展开原始日志并跳回原文件查看上下文。查询成功后可导出文本，导出内容同样保留服务名、级别、时间、来源行号及原始日志。

命令行 `request-trail` 可查询指定的一个或多个文件，并输出文本或 JSON。它与上文的 `trace` 命令不同：`trace` 可生成独立 HTML 报告，`request-trail` 用于终端查询和结构化 JSON 输出。以下示例使用仓库中的样例日志：

```sh
logloom request-trail demo-order-205 examples/request_timeline/gateway.jsonl examples/request_timeline/orders.log examples/request_timeline/payments.jsonl
logloom request-trail trace-17 ./api.log ./jobs.log --kind trace_id --json
logloom request-trail trace-17 ./api.log ./jobs.log \
  --pattern 'trace[=: ]+([A-Za-z0-9-]+)'
```

`request-trail` 按编号精确匹配。默认同时查找请求 ID 和追踪 ID，可以用 `--kind request_id` 或 `--kind trace_id` 限定类型。`--json` 输出包含事件及来源行号的 JSON。

#### 适用的日志格式

- JSONL 每行包含一个 JSON 对象，使用 `request_id` 或 `trace_id` 字段标识请求。嵌套对象中的同名字段也会识别，例如 `context.request_id`。
- 普通文本用键值标注编号，例如 `request_id=req-42`、`trace_id=trace-17`、`request=req-42`、`trace=trace-17` 或 `req_id: req-42`。
- 可用 `--pattern` 从原始行提取非标准写法中的编号。正则的第一捕获组有匹配时取其内容，否则取整段匹配。使用此选项时省略 `--kind`。

有可解析时间戳的匹配事件按时间升序排列。同一时间戳的记录按显式输入文件顺序及原始行号排列。从第二条有时间的事件起，每条显示与上一条有时间事件的间隔。缺少可解析时间的记录单独列在“无可识别时间的记录”部分。观测时间跨度只取最早与最晚可识别时间戳之差。解读事件先后或请求耗时时，还需要考虑日志覆盖范围和各来源的时钟差。网页“导出文本”会导出当前编号的时间线，保留事件时间、服务名、来源行号、级别、原始日志及无时间记录。

用真实 CLI 和本机 Chromium 验证跨文件查询、排序及网页下载导出（需安装 Python Playwright，并使用已有 Chromium）：

```sh
bash scripts/smoke_log_correlation.sh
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

`compare` 默认会归一化常见时间戳和请求编号，同时保留其他数字。需要逐字比较时使用 `--no-normalize`

```sh
logloom compare ./release-before.log ./release-after.log
logloom compare ./release-before.log ./release-after.log --no-normalize --json
```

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

## 历史 CI 失败取证与恢复

以下记录对应提交 `52e4cbb9c89225fb107337fa0d488e59a87cf242` 的历史失败，不代表当前提交的 CI 结果：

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

当时的根因是 `src/error_groups.rs` 已提交，但模块声明和二进制入口导入被误删，导致 `cargo test` 编译二进制测试目标时找不到 `ErrorGroup`、`matches_error_group` 和 `error_groups`。当前 `main` 已包含 `src/lib.rs` 的 `pub mod error_groups;` 以及 `src/main.rs` 的对应导入；本次修改不再改动这些接线，也不删除测试、断言或 CI 门禁。

要在不切换当前工作区的情况下复现历史编译失败，可把该提交导出到临时目录（本地需已取得此提交对象，并具备 Rust 工具链及依赖）：

```sh
repro_dir=$(mktemp -d "${TMPDIR:-/tmp}/logloom-ci-failure.XXXXXX")
git archive 52e4cbb9c89225fb107337fa0d488e59a87cf242 | tar -x -C "$repro_dir"
(cd "$repro_dir" && cargo test) > "$repro_dir/cargo-test.log" 2>&1 || printf 'cargo test 退出码：%s\n' "$?"
cat "$repro_dir/cargo-test.log"
```

历史失败的预期退出码为 `101`，应核对上述 `E0425`，而不是将依赖下载失败等其他错误视为复现成功。

### 日志查询恢复冒烟失败复现与修复对照

官方失败运行的原始取证保存在 [`docs/log-query-recovery/evidence/official-failure.log`](docs/log-query-recovery/evidence/official-failure.log)。该证据对应官方 CI run [#126](https://github.com/zhyzx35607/logloom/actions/runs/50234431826)、job `154931898752` 和提交 `b5d7d2a07d17026451cf67aee40467bfd99d4178`。官方 job 页面 HTML 中可直接看到以下原始片段：

```html
<strong>格式检查</strong>
<div>Process completed with exit code 1.</div>
<check-step data-name="测试" data-conclusion="skipped" ...>
<check-step data-name="Clippy" data-conclusion="skipped" ...>
```

取证时匿名 REST API 下载官方日志返回 `HTTP/2 403`（`x-ratelimit-remaining: 0`），直接日志页返回 `HTTP/2 404 Not Found`；因此不能把本地输出冒充官方正文。官方页面片段、请求状态和未包含 Cookie、会话头、真实 IP 的说明均原样记录在上述证据文件中。

本次日志查询红灯的真实复现与修复后对照分别保存在 [`pre-fix-reproduction.log`](docs/log-query-recovery/evidence/pre-fix-reproduction.log) 和 [`post-fix-reproduction.log`](docs/log-query-recovery/evidence/post-fix-reproduction.log)：

- 修复前基线 `ebccf72f5bb995df51276034e7e6b503f980720b` 使用同一命令 `python3 scripts/smoke_log_query_recovery.py target/release/logloom`，退出码为 `1`，在 `check_cli_query` 报 `AssertionError: 命令行帮助未说明关键词查询`；这是真实 CLI 的帮助输出缺少 `--query` 接线，而非伪造的单元测试失败。
- 修复后提交 `0872908c77d1e83e6abdd344238ba1c9654728fa` 先执行 `CARGO_BUILD_JOBS=2 cargo build --release`，再执行同一冒烟脚本，构建和冒烟均退出码为 `0`，并输出“日志查询恢复冒烟验证通过：文件与标准输入查询、错误事件和 JSONL 导出均保留预期原文及行号。”

异常对应正式入口 [`.github/workflows/ci.yml:34-35`](.github/workflows/ci.yml#L34-L35) 的“日志查询恢复冒烟验证”：工作流在发布构建后直接运行 `python3 scripts/smoke_log_query_recovery.py target/release/logloom`。根因是正式 CLI 顶层入口没有把解析出的 `Options.query` 传给筛选输出，也没有调用已有的 `SearchFilter.query` 搜索路径；底层 `SearchFilter.query`、索引搜索、文件/标准输入加载和导出能力原本已经存在。本次修复只补齐顶层查询参数接线、帮助文本和上下文错误提示，保留现有测试、断言、冒烟检查及 CI 门禁，未删除或弱化任何验证。

### 一键恢复验证

先构建真实 CLI，再运行仓库提供的恢复脚本。脚本使用 `tests/fixtures/release-failure.jsonl`，把标准输出和错误输出完整保存到 `${TMPDIR}`，并断言筛选结果数量、原始行号和错误消息：

```sh
cargo build --release
LOGLOOM_BIN="${CARGO_TARGET_DIR:-target}/release/logloom" bash scripts/smoke_ci_recovery.sh
```

也可以显式指定二进制和临时目录：

```sh
LOGLOOM_BIN="${CARGO_TARGET_DIR:-target}/release/logloom" \
TMPDIR="${TMPDIR:-/tmp}" bash scripts/smoke_ci_recovery.sh
```

成功时脚本输出结果文件路径，例如 `logloom-ci-recovery.<随机后缀>.log`；使用 `cat` 查看完整 CLI 输出。预期命中 1 条 `ERROR` 记录，即样例第 6 行“数据库连接池耗尽，等待连接超时 30 秒”。

### 2026-12-18 格式检查失败取证

官方 CI run [#126](https://github.com/zhyzx35607/logloom/actions/runs/50234431826) 对提交 `b5d7d2a07d17026451cf67aee40467bfd99d4178` 执行工作流命令 `cargo fmt --check` 时失败；后续测试、Clippy、发布构建和冒烟步骤因前置格式检查失败而未执行。匿名 REST API 无法下载该次官方日志（返回 403），所以以下是导出失败提交后本地原样运行该命令的完整输出，不是官方日志：

```text
Diff in /tmp/logloom-fmt-repro-b5d7d2a/src/lib.rs:20:
 pub mod log_level_insights;
 pub mod multiline_events;
 pub mod request_threads;
-pub mod request_trace_html;
 pub mod request_timeline;
+pub mod request_trace_html;
 pub mod request_trail;
 pub mod run_comparison;
 pub mod saved_searches;
Diff in /tmp/logloom-fmt-repro-b5d7d2a/src/request_trace_html.rs:1:
-use crate::request_trail::{RequestEvent, RequestTrail};
 use crate::multiline_events::MultilineEvent;
+use crate::request_trail::{RequestEvent, RequestTrail};
 use std::collections::HashSet;

-pub fn render_request_trail_html(
-    trail: &RequestTrail,
-    stacktraces: &[MultilineEvent],
-) -> String {
+pub fn render_request_trail_html(trail: &RequestTrail, stacktraces: &[MultilineEvent]) -> String {
     let sources = source_names(trail);
     let mut html = String::from(
         "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>请求轨迹离线报告</title><style>",
Diff in /tmp/logloom-fmt-repro-b5d7d2a/src/request_trace_html.rs:114:
         stacktrace.source == event.source
             && event.line_number.checked_add(1) == Some(stacktrace.start_line)
             && event.level.as_deref().is_some_and(|level| {
-                matches!(level.to_ascii_uppercase().as_str(), "ERROR" | "FATAL" | "CRITICAL")
+                matches!(
+                    level.to_ascii_uppercase().as_str(),
+                    "ERROR" | "FATAL" | "CRITICAL"
+                )
             })
     });
     output.push_str("<article class=\"request-event\" data-source=\"");
Diff in /tmp/logloom-fmt-repro-b5d7d2a/src/request_trace_html.rs:283:
         assert!(html.contains("id=\"source-filter\""));
         assert!(html.contains("id=\"dated-events\""));
         assert!(html.contains("id=\"undated-events\""));
-        assert!(html.contains("const matchesText = card.textContent.toLocaleLowerCase().includes(query);"));
+        assert!(html
+            .contains("const matchesText = card.textContent.toLocaleLowerCase().includes(query);"));
         assert!(html.contains("const matchesSource = !source || card.dataset.source === source;"));
         assert!(html.contains("card.hidden = !(matchesText && matchesSource);"));
     }
Diff in /tmp/logloom-fmt-repro-b5d7d2a/src/cli.rs:17:
     live_tail::LiveTail,
     multiline_events::{detect_numbered_events, MultilineEvent},
     request_threads::build_request_thread,
-    request_trace_html::render_request_trail_html,
     request_timeline::{
         build_request_timeline, build_request_timeline_for, RequestIdentifier,
         RequestIdentifierKind,
Diff in /tmp/logloom-fmt-repro-b5d7d2a/src/cli.rs:24:
     },
+    request_trace_html::render_request_trail_html,
     request_trail::build_request_trail,
     run_comparison::{
         compare_files_with_normalization, ChangeKind, RunComparison, RunComparisonGroup,
Diff in /tmp/logloom-fmt-repro-b5d7d2a/src/cli.rs:1167:
         }
         let stacktraces = events_from_store(&store);
         let report = render_request_trail_html(&trail, &stacktraces);
-        fs::write(report_path, report).map_err(|error| {
-            format!("写入 HTML 报告 {} 失败：{error}", report_path.display())
-        })?;
+        fs::write(report_path, report)
+            .map_err(|error| format!("写入 HTML 报告 {} 失败：{error}", report_path.display()))?;
         println!("已导出离线请求追踪报告：{}", report_path.display());
         println!("注意：报告可能包含原始日志中的敏感内容，请妥善保管。");
     } else if options.json {
```

根因及修复对照：`src/lib.rs` 模块顺序、`src/request_trace_html.rs` 的导入/签名/宏断言换行、`src/cli.rs` 的导入位置和 `map_err` 换行均未符合 rustfmt。修复提交 `875879c`（PR 分支）改正这些差异；它合并到主线的提交 `aee58f9` 在这三个 Rust 文件上的内容与其完全一致（`git diff 875879c aee58f9 -- src/lib.rs src/request_trace_html.rs src/cli.rs` 无差异）。`cargo fmt --check` 在 `875879c`、`aee58f9`、`90b3ad87af7b5e22ba96fa4f2bdcef1aa946070c` 和任务提交 `0b107cc01a7bf57dcc39f5c62b276484050f94e4` 均以退出码 `0` 通过。因此格式红灯已由 `aee58f9` 引入主线时修复，本次无需再改 Rust。失败提交中的本地复现退出码为 `1`，完整输出共 72 行；它只能解释格式失败原因，不能替代官方失败运行日志。

### 堆栈冒烟复验

CI 工作流先执行 `cargo build --release`，再用真实发布产物运行现有脚本：

```sh
bash scripts/smoke_stacktrace_grouping.sh target/release/logloom
```

本轮该命令退出码为 `0`。脚本对文件与标准输入两条路径均验证堆栈多行原文完整呈现，源行号保留为 `7-13`，相邻独立错误不合并、普通 `INFO` 不纳入错误、关键词/级别/时间筛选仍生效，且无匹配时给出可读提示。成功输出为“错误事件冒烟测试通过：堆栈分组、相邻独立错误、普通 INFO 排除、命令行筛选、标准输入、完整原文及顺序缩进定位、可读空结果。”

### 官方 CI run 核验

较早的官方 [CI run #127](https://github.com/zhyzx35607/logloom/actions/runs/50245826101) 整体结论为成功，Rust job 为 [154969119390](https://github.com/zhyzx35607/logloom/actions/runs/50245826101/job/154969119390)，对应完整 SHA `90b3ad87af7b5e22ba96fa4f2bdcef1aa946070c`；它是历史记录，不代表后续提交的 CI 结果。

任务提交 `0b107cc01a7bf57dcc39f5c62b276484050f94e4` 的官方 [CI run #130](https://github.com/zhyzx35607/logloom/actions/runs/50254573546)（run ID `50254573546`）整体结论为成功，Rust job 为 [154997850668](https://github.com/zhyzx35607/logloom/actions/runs/50254573546/job/154997850668)。job 页列出的 25 个步骤结论全部为 `success`，没有跳过步骤；每个步骤日志 URL 都绑定到完整 SHA `0b107cc01a7bf57dcc39f5c62b276484050f94e4`，与该提交执行 `git rev-parse HEAD` 的结果一致。匿名 REST API 查询受 403 rate limit 限制，因此依据 GitHub 官方 run/job 页面及其逐步日志链接核验，而不是声称读到了 API `head_sha` 字段。该运行验证的是上述任务提交；此段文档变更需要由后续官方 CI 运行单独验证。

上述 run #130 是历史运行，仅验证其对应的提交 `0b107cc01a7bf57dcc39f5c62b276484050f94e4`；它不包含本次新增的日志查询恢复检查，也不代表当前版本已通过 CI。当前提交的 CI 结果须以 GitHub Actions 中与完整提交 SHA 对应的实际运行及全部必需作业为准。

## 开发与验证

以下命令逐项对应 `.github/workflows/ci.yml` 中的 `run:` 步骤（本地复验设置与工作流相同的两个 Cargo 并行任务）：

```sh
CARGO_BUILD_JOBS=2 cargo fmt --check
CARGO_BUILD_JOBS=2 cargo test
CARGO_BUILD_JOBS=2 cargo clippy -- -D warnings
CARGO_BUILD_JOBS=2 cargo build --release
CARGO_BUILD_JOBS=2 bash scripts/smoke_error_context_view.sh target/release/logloom
CARGO_BUILD_JOBS=2 bash scripts/smoke_stacktrace_grouping.sh target/release/logloom
CARGO_BUILD_JOBS=2 python3 scripts/smoke_log_query_recovery.py target/release/logloom
CARGO_BUILD_JOBS=2 sh scripts/smoke_error_timeline.sh target/release/logloom
CARGO_BUILD_JOBS=2 bash scripts/smoke_field_stats.sh target/release/logloom
CARGO_BUILD_JOBS=2 python3 scripts/smoke_live_log_follow.py target/release/logloom
CARGO_BUILD_JOBS=2 bash scripts/smoke_log_bookmarks.sh
CARGO_BUILD_JOBS=2 bash scripts/smoke_request_timeline.sh
CARGO_BUILD_JOBS=2 bash scripts/smoke_event_timeline.sh
CARGO_BUILD_JOBS=2 python3 scripts/smoke_log_context.py target/release/logloom
CARGO_BUILD_JOBS=2 bash scripts/smoke_result_context.sh
CARGO_BUILD_JOBS=2 bash scripts/smoke_filtered_log_export.sh
CARGO_BUILD_JOBS=2 bash scripts/smoke_log_range_export.sh
CARGO_BUILD_JOBS=2 python3 scripts/smoke_filtered_log_csv_export.py target/release/logloom
CARGO_BUILD_JOBS=2 python3 scripts/smoke_error_summary.py target/release/logloom
CARGO_BUILD_JOBS=2 bash scripts/smoke_log_filter_report.sh target/release/logloom
CARGO_BUILD_JOBS=2 bash scripts/smoke_error_trend_report.sh target/release/logloom
CARGO_BUILD_JOBS=2 bash tests/e2e.sh target/release/logloom
```

`smoke_stacktrace_grouping.sh` 使用临时日志对工作流构建出的 `target/release/logloom` 实跑 CLI，验证多行堆栈完整显示、原始行号、普通日志排除、筛选、标准输入和无匹配提示。`smoke_log_context.py` 验证多文件上下文边界、命中标记、原始来源与行号、JSONL 和 Markdown 导出，并确认输入日志未被修改；筛选导出烟测验证筛选结果、字段转义、原始顺序及无命中结果。`tests/e2e.sh` 会在临时目录中验证真实 CLI 和本地工作台的 HTTP 行为。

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
