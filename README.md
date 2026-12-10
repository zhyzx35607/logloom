# Logloom

Logloom 是一款本地优先的日志排查工作台。运行一条命令即可打开普通文本日志、JSONL 文件或标准输入流，在浏览器中搜索、筛选和查看日志上下文。

## 功能

- 自动识别普通文本日志和逐行 JSON 日志（JSONL），支持一次打开多个文件。
- 全文搜索，并按时间范围、日志级别和 JSON 字段筛选。
- 展开任意命中项，查看它前后的日志行。
- 使用 `--follow` 追踪正在增长的日志文件；暂停时缓存新行，继续后可回看现场。
- 按关键词、日志级别和来源筛选实时日志，显示新增行数，并可选择是否跟随最新内容。
- 在普通日志和实时日志中收藏关键行、添加中文备注或取消收藏；书签保留文件、行号、时间和收藏时的上下文。
- 在独立的“排查线索”页按文件或关键词筛选收藏内容，并跳回对应日志位置；也可用 CLI 查看线索。
- 聚合异常关键词，快速定位错误和故障信息。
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

在普通日志列表或实时追踪中新日志行上选择“收藏”，可同时填写一条备注；之后可修改备注或取消收藏。每条线索会保存日志来源、行号、时间、原始内容及附近日志快照。打开工作台侧栏的“排查线索”，可按文件筛选或搜索文件名、日志内容和备注，选择线索即可回到原日志位置。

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

在工作台中输入关键词进行全文搜索，再组合时间范围、级别、来源和 JSON 字段条件。实时追踪时，筛选会应用于新到的日志。选择某条结果可展开其前后日志上下文。异常关键词统计可直接用于快速筛选相关记录，当前结果也可导出。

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
