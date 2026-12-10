# Logloom

Logloom 是一款本地优先的日志排查工作台。运行一条命令即可打开普通文本日志、JSONL 文件或标准输入流，在浏览器中搜索、筛选和查看日志上下文。

## 功能

- 自动识别普通文本日志和逐行 JSON 日志（JSONL），支持一次打开多个文件。
- 全文搜索，并按时间范围、日志级别和 JSON 字段筛选。
- 展开任意命中项，查看它前后的日志行。
- 跟随文件或标准输入中的新增日志。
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

### 标准输入与实时日志

通过 `-` 从标准输入读取日志：

```sh
cat ./app.log | logloom -
```

也可以将其他程序的输出接入工作台：

```sh
docker logs -f my-service 2>&1 | logloom -
```

对于持续追加的文件，打开后启用工作台中的实时跟随，即可查看新增行：

```sh
logloom ./app.log
```

### 搜索与筛选

在工作台中输入关键词进行全文搜索，再组合时间范围、级别和 JSON 字段条件。选择某条结果可展开其前后日志上下文。异常关键词统计可直接用于快速筛选相关记录，当前结果也可导出。

### 无浏览器模式与检查

使用 `--no-open` 启动服务但不自动打开浏览器。`--check` 用于加载和检查日志后退出，适合脚本或冒烟验证：

```sh
logloom ./app.jsonl --no-open --check
```

## 开发与验证

```sh
cargo fmt --check
cargo test
cargo clippy -- -D warnings
```

CI 会执行格式检查、编译和临时日志文件端到端冒烟验证。
