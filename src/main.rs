use logloom::{
    context_window::context_for_line,
    diagnostic_exports::{build_diagnostic_export_from_ids, render_markdown},
    error_groups::{
        error_group_export, error_group_report, error_message_ranking_report, matches_error_group,
        render_error_group_export_html, ErrorGroupFilter, ErrorGroupReport,
        ErrorMessageRankingReport,
    },
    error_timeline::{build_error_timeline, ErrorTimeline, ErrorTimelineFilter},
    event_timeline::{
        build_event_timeline, parse_window_seconds, render_event_timeline_markdown,
        EventTimelineFilter,
    },
    field_stats::{field_stats_report, FieldStatsFilter},
    filtered_log_export::{render_csv, render_jsonl},
    live_tail::{LiveTail, TailStatus},
    log_level_insights::level_insights,
    multiline_events::{detect_numbered_events, MultilineEvent},
    recommended_granularity,
    run_comparison::compare_entries_with_sources,
    time_navigation::parse_timestamp,
    Bookmark, BookmarkFilter, BookmarkStore, LogEntry, LogStore, SavedSearchStore, SearchFilter,
    VolumeTimelineGranularity,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Cursor, Read};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

mod cli;

type SharedState = Arc<RwLock<AppState>>;

struct AppState {
    store: LogStore,
    sources: Vec<String>,
    source_generations: HashMap<String, u64>,
    tailers: Vec<TailerStatus>,
    tailer_generation: u64,
    bookmarks: BookmarkStore,
    saved_searches: SavedSearchStore,
}

#[derive(Serialize)]
struct TailerEvent {
    generation: u64,
    status: TailStatus,
    offset: u64,
}

#[derive(Serialize)]
struct TailerStatus {
    source: String,
    status: TailStatus,
    offset: u64,
    event: Option<TailerEvent>,
}

struct Options {
    paths: Vec<String>,
    no_open: bool,
    check: bool,
    follow: bool,
    from: Option<String>,
    to: Option<String>,
    query: Option<String>,
    level: Option<String>,
    level_stats: bool,
    context_before: usize,
    context_after: usize,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("错误：{error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if cli::try_run(&arguments)? {
        return Ok(());
    }
    let options = parse_options()?;
    if options.paths.is_empty() {
        print_help();
        return Ok(());
    }

    let mut store = LogStore::new();
    let mut sources = Vec::new();
    let mut source_generations = HashMap::new();
    let mut file_tailers = Vec::new();
    let mut tailers = Vec::new();
    let mut loaded_files = HashSet::new();
    let stdin_source = unique_stdin_source(&options.paths);
    let mut stdin_seen = false;
    for source in &options.paths {
        if source == "-" {
            if stdin_seen {
                continue;
            }
            stdin_seen = true;
            sources.push(stdin_source.clone());
            source_generations.insert(stdin_source.clone(), 0);
            if options.check
                || options.has_time_range()
                || options.query.is_some()
                || options.level.is_some()
                || options.level_stats
            {
                store
                    .load_reader(BufReader::new(io::stdin().lock()), stdin_source.clone())
                    .map_err(|error| format!("读取标准输入失败：{error}"))?;
            }
        } else {
            let path = PathBuf::from(source);
            let canonical_path = fs::canonicalize(&path)
                .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
            if !loaded_files.insert(canonical_path) {
                continue;
            }

            let source = path.display().to_string();
            let snapshot_len = fs::metadata(&path)
                .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?
                .len();
            let file = File::open(&path)
                .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
            let first_entry = store.entries.len();
            store
                .load_reader(BufReader::new(file.take(snapshot_len)), source.clone())
                .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
            let line_number = store.entries.len() - first_entry;
            sources.push(source.clone());
            source_generations.insert(source.clone(), 0);
            file_tailers.push(LiveTail::new(
                path,
                source.clone(),
                snapshot_len,
                line_number,
            ));
            tailers.push(TailerStatus {
                source,
                status: TailStatus::Watching,
                offset: snapshot_len,
                event: None,
            });
        }
    }

    if options.level_stats {
        print_level_insights(&store, options.from.as_deref(), options.to.as_deref());
    }
    if options.has_time_range()
        || options.query.is_some()
        || options.level.is_some()
        || options.level_stats
    {
        if options.has_time_range() || options.query.is_some() || options.level.is_some() {
            print_filtered_results(
                &store,
                options.query.as_deref(),
                options.level.as_deref(),
                options.from.as_deref(),
                options.to.as_deref(),
                options.context_before,
                options.context_after,
            );
        }
        return Ok(());
    }

    if options.check {
        check_store(&store)?;
        return Ok(());
    }

    let bookmarks =
        BookmarkStore::open_default().map_err(|error| format!("读取书签存储失败：{error}"))?;
    let saved_searches =
        SavedSearchStore::open_default().map_err(|error| format!("读取已保存搜索失败：{error}"))?;
    let state = Arc::new(RwLock::new(AppState {
        store,
        sources,
        source_generations,
        tailers,
        tailer_generation: 0,
        bookmarks,
        saved_searches,
    }));
    let server =
        Server::http("127.0.0.1:0").map_err(|error| format!("启动本地服务失败：{error}"))?;
    let address: SocketAddr = server
        .server_addr()
        .to_ip()
        .ok_or_else(|| "无法读取本地服务地址".to_string())?;
    let url = if options.follow {
        format!("http://{address}/?follow=1")
    } else {
        format!("http://{address}/")
    };

    start_file_tailers(file_tailers, Arc::clone(&state));
    if stdin_seen {
        start_stdin_reader(Arc::clone(&state), stdin_source);
    }

    println!("本地日志工作台已启动：{url}");
    if !options.no_open {
        open_browser(&url);
    }
    for request in server.incoming_requests() {
        serve_request(request, &state);
    }
    Ok(())
}

fn parse_options() -> Result<Options, String> {
    parse_options_from(env::args().skip(1).collect())
}

fn unique_stdin_source(paths: &[String]) -> String {
    let used_sources = paths
        .iter()
        .filter(|path| path.as_str() != "-")
        .map(|path| PathBuf::from(path).display().to_string())
        .collect::<HashSet<_>>();
    let mut source = "stdin".to_string();
    let mut suffix = 1;
    while used_sources.contains(&source) {
        source = format!("stdin#{suffix}");
        suffix += 1;
    }
    source
}

fn parse_options_from(arguments: Vec<String>) -> Result<Options, String> {
    let mut options = Options {
        paths: Vec::new(),
        no_open: false,
        check: false,
        follow: false,
        from: None,
        to: None,
        query: None,
        level: None,
        level_stats: false,
        context_before: 0,
        context_after: 0,
    };
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index].as_str();
        match argument {
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--no-open" => options.no_open = true,
            "--check" => options.check = true,
            "--follow" => options.follow = true,
            "--level-stats" | "--级别统计" => options.level_stats = true,
            "-q" | "--query" | "--关键词" => {
                let query = next_option_value(&arguments, &mut index, argument)?;
                if query.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空关键词"));
                }
                options.query = Some(query);
            }
            "--level" | "--级别" => {
                let level = next_option_value(&arguments, &mut index, argument)?;
                if level.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(level);
            }
            "--起始时间" | "--from" => {
                options.from = Some(next_option_value(&arguments, &mut index, argument)?);
            }
            "--结束时间" | "--to" => {
                options.to = Some(next_option_value(&arguments, &mut index, argument)?);
            }
            "--before-context" | "--context-before" => {
                options.context_before = next_context_count(&arguments, &mut index, argument)?;
            }
            "--after-context" | "--context-after" => {
                options.context_after = next_context_count(&arguments, &mut index, argument)?;
            }
            "-" => options.paths.push(argument.to_string()),
            _ if argument.starts_with('-') => {
                return Err(format!(
                    "未知选项：{argument}\n运行 `logloom --help` 查看用法"
                ));
            }
            _ => options.paths.push(argument.to_string()),
        }
        index += 1;
    }
    for (option, value) in [
        ("--起始时间", options.from.as_deref()),
        ("--结束时间", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if (options.context_before > 0 || options.context_after > 0)
        && options.level.is_none()
        && !options.has_time_range()
        && options.query.is_none()
    {
        return Err("上下文选项需要搭配 --query、--level、--from 或 --to 筛选条件".to_string());
    }
    Ok(options)
}

fn next_option_value(args: &[String], index: &mut usize, option: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("选项 {option} 需要一个值"))
}

fn next_context_count(args: &[String], index: &mut usize, option: &str) -> Result<usize, String> {
    next_option_value(args, index, option)?
        .parse::<usize>()
        .map_err(|_| format!("选项 {option} 需要非负整数"))
}

fn print_help() {
    println!("离线 HTML 导出：logloom trace --request-id <编号> --html <路径> <日志文件或目录...>");
    println!("时间窗口上下文命令：\n  logloom time-window-context <日志文件...> --from <时间> --to <时间> [--before 数量] [--after 数量] [--output <Markdown路径>]\n  按包含边界的时间范围筛选多份日志，按时间排序并保留来源、行号和前后文；运行 `logloom time-window-context --help` 查看详情。");
    println!(
        "logloom — 本地日志快速排查工作台\n\n用法：\n  logloom <文件> [文件...] [选项]\n  命令 | logloom - [选项]\n  logloom --follow <文件> [文件...]\n  logloom stacktraces <日志文件...> [--summary <摘要>] [--json]\n  logloom error-window-compare <日志文件...> --before-from <时间> --before-to <时间> --after-from <时间> --after-to <时间> [--json]\n  logloom context --file <文件> --line <行号> [--before 数量] [--after 数量]\n  logloom request --field <字段> --value <值> <日志文件或目录...>\n  logloom trace --request-id <编号> [--field <字段>] [--json] <日志文件或目录...>\n  logloom request-trail <编号> <日志文件...> [--kind request_id|trace_id] [--pattern 正则] [--json]\n  logloom request-timeline <编号> <日志文件...> [--kind request_id|trace_id] [--pattern 正则] [--json]\n\n命令：\n  stacktraces      按异常摘要查看 Python 与 Java 多行堆栈（兼容“堆栈”）\n  compare          比较两次运行的日志（兼容 diff）\n  error-window-compare  比较两个时间窗口内的错误组\n  request          按字段和值精确查找跨文件请求记录\n  trace            按请求编号汇总跨文件日志轨迹（兼容“追踪”）\n  request-trail    汇总跨文件的请求轨迹（兼容 trail、request-timeline、timeline、请求轨迹、请求时间线）\n  context          查看指定日志行的前后上下文\n  saved-searches   查看或执行已保存搜索\n  bookmarks        查看排查线索（兼容 clues）\n  使用 logloom <命令> --help 查看命令详情\n\n选项：\n  -q, --query <关键词>  按日志内容全文查询（兼容 --关键词；多个词均需匹配）\n  --级别 <级别>         按 DEBUG、INFO、WARN、ERROR 等级筛选并打印原始日志行（兼容 --level）\n  --级别统计            输出各级别数量和时间段峰值（兼容 --level-stats）\n  --起始时间 <时间>     筛选此时间及之后的日志（兼容 --from）\n  --结束时间 <时间>     筛选此时间及之前的日志（兼容 --to）\n                       可用 YYYY-MM-DD、ISO 时间或 Unix 时间戳；筛选选项会打印命中日志并退出\n  --before-context <数量>  每条命中日志前显示同一来源的上下文行（兼容 --context-before）\n  --after-context <数量>   每条命中日志后显示同一来源的上下文行（兼容 --context-after）\n                       上下文仅与查询、级别或时间筛选搭配使用；命中行以 > 标记\n  --follow              启动后自动进入实时跟随模式\n  --no-open             启动本地工作台但不自动打开浏览器\n  --check               加载日志并验证索引、搜索、筛选和堆栈事件后退出\n  -h, --help            显示此帮助\n\n示例：\n  logloom app.log\n  logloom app.log --query '数据库 连接失败'\n  logloom --query timeout --level ERROR ./app.log\n  cat app.log | logloom - --query '连接超时'\n  logloom app.log --level ERROR --before-context 2 --after-context 3\n  logloom stacktraces ./app.log --summary 'ValueError: invalid input'\n  logloom context --file app.log --line 42 --before 10 --after 10\n  logloom request --field request_id --value req-42 ./logs\n  logloom trace --request-id req-42 ./logs\n  logloom 追踪 --请求编号 trace-42 --请求字段 trace_id ./api.log ./worker.log --json\n  logloom request-trail req-42 ./api.log ./worker.log\n  logloom request-trail trace-42 ./api.log ./worker.log --kind trace_id\n  logloom request-timeline trace-42 ./api.log ./worker.log --kind trace_id\n  logloom stacktraces ./worker.log --summary 'TimeoutError'\n  logloom app.log --级别统计 --起始时间 2025-03-01 --结束时间 2025-03-02\n  cat app.log | logloom - --from 2025-03-01T10:00:00Z\n  logloom --follow app.log worker.log"
    );
    println!("\n请求轨迹字段匹配用法：\n  logloom request-trail <编号> <日志文件...> [--field <字段>] [--kind request_id|trace_id] [--pattern 正则] [--json]\n  logloom request-timeline <编号> <日志文件...> [--field <字段>] [--kind request_id|trace_id] [--pattern 正则] [--json]\n  --field、--kind 和 --pattern 不能组合使用。");
    println!("\n发布前后错误对比命令：\n  logloom error-log-compare <发布前日志> <发布后日志> [--json | --output <报告路径>]\n  logloom 错误日志对比 <发布前日志> <发布后日志> [--json | --output <报告路径>]\n  对比新增、消失及次数变化的错误分组，保留原始日志、来源和行号；运行 `logloom error-log-compare --help` 查看详情。");
    println!("\nJSON 字段筛选命令：\n  logloom json-filter <日志文件或目录...> --field <字段路径> --value <值>\n  logloom JSON筛选 ./logs --字段 context.service --值 payments\n  逐行筛选 JSON，并显示匹配记录的来源、原始行号和内容；运行 `logloom json-filter --help` 查看详情。");
    println!("\n事件时间线命令：\n  logloom event-timeline <日志文件...> [选项]\n  logloom 事件时间线 <日志文件...> [选项]\n  使用 `logloom event-timeline --help` 查看详情。");
    println!("\n事件摘要命令：\n  logloom incident-brief <日志文件...> [选项]\n  logloom 事件摘要 <日志文件...> [选项]\n  根据筛选条件生成 Markdown 事件摘要；运行 `logloom incident-brief --help` 查看详情。");
    println!("\n错误时间线命令：\n  logloom error-timeline <日志文件...> [--window 5m] [--from 时间] [--to 时间]\n  按时间窗口统计错误数量并保留来源行号；运行 `logloom error-timeline --help` 查看详情。");
    println!(
        "\n实时跟随新增日志：\n  logloom follow <日志文件...> [--query <关键词>] [--level <级别>]\n  logloom 实时跟随 <日志文件...> [--关键词 <词>] [--级别 <级别>]\n  按 Ctrl-C 停止，输出保留来源路径、行号与原始内容。运行 `logloom follow --help` 查看详情。"
    );
    println!(
        "\n更多命令：\n  diagnostic-export <日志文件...> --output <路径> [选项] — 将当前筛选命中及前后文导出为可分享的 Markdown 排查摘录\n  error-summary <日志文件...> --format json|markdown|html [选项] — 按服务、级别和时间筛选错误分组；JSON 加 --share 或选择 HTML 可导出脱敏报告\n  error-clusters <日志文件...> [--format text|json|markdown|html] [选项] — 归并 ERROR、FATAL 和 CRITICAL 日志，默认输出文本表格（错误归并）\n  error-message-rank <日志文件...> [--top <数量>] [--json] — 按完整错误消息精确排行，并保留原始记录位置\n  peaks --granularity <1m|5m> <日志文件...> — 按 1 分钟或 5 分钟窗口统计错误高峰"
    );
    println!("\n日志导出：\n  logloom export <日志文件...> --format jsonl|csv --output <路径> [筛选选项]");
    println!("\n错误上下文命令：\n  logloom error-context <日志文件...> [--before 数量] [--after 数量] [--query 关键词]\n  logloom 错误上下文 <日志文件...> [选项]\n  查看 ERROR、FATAL 与 CRITICAL 日志及前后上下文；支持用 - 从标准输入读取。运行 `logloom error-context --help` 查看详情。");
    println!("\n错误事件命令：\n  logloom error-events <日志文件...> [--query 文本] [--level 级别] [--from 时间] [--to 时间] [--json]\n  logloom 错误事件 <日志文件...> [选项]\n  合并 Python、Java 异常堆栈与相邻错误标题，保留原始行号。运行 `logloom error-events --help` 查看详情。");
}

impl Options {
    fn has_time_range(&self) -> bool {
        self.from.is_some() || self.to.is_some()
    }
}

fn print_filtered_results(
    store: &LogStore,
    query: Option<&str>,
    level: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
    context_before: usize,
    context_after: usize,
) {
    let ids = store.search(&SearchFilter {
        query: query.unwrap_or_default().to_string(),
        level: level.map(str::to_string),
        from: from.map(str::to_string),
        to: to.map(str::to_string),
        ..SearchFilter::default()
    });
    if query.is_some() && level.is_none() && from.is_none() && to.is_none() {
        println!("关键词查询结果（{} 条）：", ids.len());
    } else if level.is_none() && (from.is_some() || to.is_some()) {
        println!("时间范围筛选结果（{} 条）：", ids.len());
    } else {
        println!("日志筛选结果（{} 条）：", ids.len());
    }
    if context_before == 0 && context_after == 0 {
        for id in ids {
            if let Some(entry) = store.entries.get(id) {
                println!("{}:{}: {}", entry.source, entry.line_number, entry.raw);
            }
        }
        return;
    }

    let matched_ids = ids.into_iter().collect::<HashSet<_>>();
    for (entry, is_match) in context_results(store, &matched_ids, context_before, context_after) {
        let marker = if is_match { ">" } else { " " };
        println!(
            "{}:{}: {marker} {}",
            entry.source, entry.line_number, entry.raw
        );
    }
}

fn context_results<'a>(
    store: &'a LogStore,
    matched_ids: &HashSet<usize>,
    context_before: usize,
    context_after: usize,
) -> Vec<(&'a LogEntry, bool)> {
    let mut displayed_ids = matched_ids.clone();
    for id in matched_ids {
        displayed_ids.extend(
            store
                .context(*id, context_before, context_after)
                .into_iter()
                .map(|entry| entry.id),
        );
    }

    let mut source_order = HashMap::new();
    for entry in &store.entries {
        let next_order = source_order.len();
        source_order
            .entry(entry.source.as_str())
            .or_insert(next_order);
    }

    let mut entries = store
        .entries
        .iter()
        .filter(|entry| displayed_ids.contains(&entry.id))
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| {
        (
            source_order[entry.source.as_str()],
            entry.file_generation,
            entry.line_number,
            entry.id,
        )
    });
    entries
        .into_iter()
        .map(|entry| (entry, matched_ids.contains(&entry.id)))
        .collect()
}

fn print_level_insights(store: &LogStore, from: Option<&str>, to: Option<&str>) {
    let summary = level_insights(&store.entries, None, from, to, 24);
    println!("级别统计（{} 条）：", summary.total);
    if summary.levels.is_empty() {
        println!("  暂无可识别的日志级别");
    } else {
        for level in &summary.levels {
            println!("  {}: {} 条", level.level, level.count);
        }
    }
    if let Some(peak) = summary.peaks.first() {
        if let Some(entry) = store.entries.get(peak.first_id) {
            let interval = if peak.end_inclusive {
                format!("[{}, {}]", peak.start, peak.end)
            } else {
                format!("[{}, {})", peak.start, peak.end)
            };
            println!(
                "时间段峰值：{} {} 条，范围 {} Unix 秒（首条日志：{}:{}）",
                peak.peak_level, peak.count, interval, entry.source, entry.line_number
            );
        }
    } else {
        println!("峰值：暂无可识别的时间戳");
    }
}

fn check_store(store: &LogStore) -> Result<(), String> {
    let all = store.search(&SearchFilter::default());
    if all.len() != store.entries.len() {
        return Err("索引检查失败：默认搜索结果数与日志条数不一致".to_string());
    }

    if let Some(first) = store.entries.first() {
        let sample = if first.message.is_empty() {
            first.raw.as_str()
        } else {
            first.message.as_str()
        };
        let query = sample.split_whitespace().next().unwrap_or(sample);
        if !query.is_empty() {
            let results = store.search(&SearchFilter {
                query: query.to_string(),
                ..SearchFilter::default()
            });
            if !results.contains(&first.id) {
                return Err("搜索检查失败：无法检索首条日志".to_string());
            }
        }

        if let Some(level) = &first.level {
            let results = store.search(&SearchFilter {
                level: Some(level.clone()),
                ..SearchFilter::default()
            });
            if !results.contains(&first.id) {
                return Err("级别筛选检查失败：首条日志未出现在筛选结果中".to_string());
            }
        }

        if let Some((field, value)) = first.fields.iter().next() {
            let results = store.search(&SearchFilter {
                field: Some(field.clone()),
                value: Some(value.clone()),
                ..SearchFilter::default()
            });
            if !results.contains(&first.id) {
                return Err("字段筛选检查失败：首条日志未出现在筛选结果中".to_string());
            }
        }
    }

    let events = events_from_store(store);
    let raw_by_source_line = store
        .entries
        .iter()
        .map(|entry| {
            (
                (entry.source.as_str(), entry.line_number),
                entry.raw.as_str(),
            )
        })
        .collect::<HashMap<_, _>>();
    for event in &events {
        let original = event
            .lines
            .iter()
            .filter_map(|line| raw_by_source_line.get(&(event.source.as_str(), line.line_number)))
            .copied()
            .collect::<Vec<_>>();
        if original.len() != event.lines.len() || original.join("\n") != event.raw {
            return Err(format!(
                "堆栈事件检查失败：{}:{}-{} 的原始日志行不完整",
                event.source, event.start_line, event.end_line
            ));
        }
    }

    println!(
        "检查通过：读取 {} 条日志，索引、搜索、筛选正常，识别 {} 段堆栈事件。",
        store.entries.len(),
        events.len()
    );
    if let Some(entry) = store
        .entries
        .iter()
        .find(|entry| entry.raw.contains("数据库连接失败"))
    {
        let mut filter = SearchFilter {
            query: "数据库连接失败".to_string(),
            level: Some("error".to_string()),
            ..SearchFilter::default()
        };
        if entry.fields.contains_key("msg") {
            filter.field = Some("msg".to_string());
            filter.value = Some("数据库连接失败".to_string());
        }
        if store.search(&filter).contains(&entry.id) {
            println!("搜索检查通过：命中“数据库连接失败”，级别和 JSON 字段筛选正常。");
        } else {
            return Err("代表性检查失败：数据库错误未通过搜索和字段筛选".to_string());
        }
    }
    Ok(())
}

fn start_file_tailers(mut tailers: Vec<LiveTail>, state: SharedState) {
    if tailers.is_empty() {
        return;
    }
    thread::spawn(move || loop {
        for (index, tailer) in tailers.iter_mut().enumerate() {
            let report = tailer.poll();
            let mut app_state = state.write().unwrap();
            let AppState {
                store,
                source_generations,
                tailers: statuses,
                tailer_generation,
                ..
            } = &mut *app_state;
            source_generations.insert(tailer.source().to_string(), report.file_generation);
            for record in report.records {
                store.append_line_in_generation(
                    record.source,
                    record.line_number,
                    record.file_generation,
                    record.raw,
                );
            }
            if let Some(status) = statuses.get_mut(index) {
                update_tailer_status(status, report.status, report.offset, tailer_generation);
            }
        }
        thread::sleep(Duration::from_millis(400));
    });
}

fn update_tailer_status(
    tailer: &mut TailerStatus,
    status: TailStatus,
    offset: u64,
    generation: &mut u64,
) {
    let is_new_issue = status != TailStatus::Watching && status != tailer.status;
    tailer.status = status.clone();
    tailer.offset = offset;
    if is_new_issue {
        *generation = generation.saturating_add(1);
        tailer.event = Some(TailerEvent {
            generation: *generation,
            status,
            offset,
        });
    }
}

fn acknowledge_tailer_events(tailers: &mut [TailerStatus], generation: Option<u64>) {
    let Some(generation) = generation else {
        return;
    };
    for tailer in tailers {
        if tailer
            .event
            .as_ref()
            .is_some_and(|event| event.generation <= generation)
        {
            tailer.event = None;
        }
    }
}

fn tail_page(store: &LogStore, after: isize, limit: usize) -> (Vec<&LogEntry>, isize, bool) {
    let limit = limit.clamp(1, 1000);
    let scanned = store
        .entries
        .iter()
        .filter(|entry| entry.id as isize > after)
        .take(limit.saturating_add(1))
        .collect::<Vec<_>>();
    let has_more = scanned.len() > limit;
    let results = scanned.into_iter().take(limit).collect::<Vec<_>>();
    let next_after = results.last().map_or(after, |entry| entry.id as isize);
    (results, next_after, has_more)
}

fn start_stdin_reader(state: SharedState, source: String) {
    thread::spawn(move || {
        let stdin = io::stdin();
        let mut input = stdin.lock();
        let mut line = String::new();
        let mut line_number = 0;
        loop {
            line.clear();
            match input.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if line.ends_with('\n') {
                        line.pop();
                    }
                    if line.ends_with('\r') {
                        line.pop();
                    }
                    line_number += 1;
                    state
                        .write()
                        .unwrap()
                        .store
                        .append_line(&source, line_number, line.clone());
                }
            }
        }
    });
}

fn serve_request(mut request: Request, state: &SharedState) {
    let method = request.method().clone();
    let request_url = request.url().to_string();
    let (path, query_string) = request_url
        .split_once('?')
        .map_or((request_url.as_str(), ""), |(path, query)| (path, query));
    let query = parse_query(query_string);

    if method != Method::Get
        && method != Method::Post
        && method != Method::Patch
        && method != Method::Delete
    {
        respond(
            request,
            Response::from_string("").with_status_code(StatusCode(405)),
        );
        return;
    }

    match (method, path) {
        (Method::Get, "/" | "/index.html") => respond(
            request,
            text_response(
                include_str!("../web/index.html"),
                "text/html; charset=utf-8",
            ),
        ),
        (Method::Get, "/app.js") => respond(
            request,
            text_response(
                include_str!("../web/app.js"),
                "text/javascript; charset=utf-8",
            ),
        ),
        (Method::Get, "/style.css") => respond(
            request,
            text_response(include_str!("../web/style.css"), "text/css; charset=utf-8"),
        ),
        (Method::Get, "/api/timeline") => {
            let state = state.read().unwrap();
            let entries = state
                .store
                .search(&timeline_filter(&query))
                .into_iter()
                .filter_map(|id| state.store.entries.get(id))
                .collect::<Vec<_>>();
            let granularity = match query.get("granularity") {
                Some(value) => match value.parse::<VolumeTimelineGranularity>() {
                    Ok(granularity) => granularity,
                    Err(error) => {
                        respond(
                            request,
                            Response::from_string(error).with_status_code(StatusCode(400)),
                        );
                        return;
                    }
                },
                None => recommended_granularity(entries.iter().copied()),
            };
            let timeline = logloom::build_volume_timeline(entries.iter().copied(), granularity);
            respond(request, json_response(&timeline));
        }
        (Method::Get, "/api/error-timeline") => {
            let state = state.read().unwrap();
            match filtered_error_timeline(&state.store, &query) {
                Ok(timeline) => respond(request, json_response(&timeline)),
                Err(error) => respond(
                    request,
                    Response::from_string(error).with_status_code(StatusCode(400)),
                ),
            }
        }
        (Method::Get, "/api/time-window-context") => {
            let Some(from) = query.get("from").filter(|value| !value.trim().is_empty()) else {
                respond(
                    request,
                    Response::from_string("请提供起始时间参数 from")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };
            let Some(to) = query.get("to").filter(|value| !value.trim().is_empty()) else {
                respond(
                    request,
                    Response::from_string("请提供结束时间参数 to")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };
            let parse_context_count = |key: &str| {
                query.get(key).map_or(Ok(5), |value| {
                    value
                        .parse::<usize>()
                        .map_err(|_| format!("参数 {key} 必须是非负整数"))
                })
            };
            let before = match parse_context_count("before") {
                Ok(before) => before,
                Err(error) => {
                    respond(
                        request,
                        Response::from_string(error).with_status_code(StatusCode(400)),
                    );
                    return;
                }
            };
            let after = match parse_context_count("after") {
                Ok(after) => after,
                Err(error) => {
                    respond(
                        request,
                        Response::from_string(error).with_status_code(StatusCode(400)),
                    );
                    return;
                }
            };
            let format = query.get("format").map(String::as_str).unwrap_or("json");
            let state = state.read().unwrap();
            match logloom::time_window_context::build_time_window_context(
                &state.store.entries,
                from,
                to,
                before,
                after,
            ) {
                Ok(report) if format == "markdown" => respond(
                    request,
                    text_response(
                        logloom::time_window_context::render_time_window_context_markdown(&report),
                        "text/markdown; charset=utf-8",
                    ),
                ),
                Ok(report) => respond(request, json_response(&report)),
                Err(error) => respond(
                    request,
                    Response::from_string(error).with_status_code(StatusCode(400)),
                ),
            }
        }
        (Method::Get, "/api/event-timeline") => {
            let filter = match event_timeline_filter(&query) {
                Ok(filter) => filter,
                Err(error) => {
                    respond(
                        request,
                        Response::from_string(error).with_status_code(StatusCode(400)),
                    );
                    return;
                }
            };
            let format = query.get("format").map(String::as_str).unwrap_or("json");
            if !matches!(format, "json" | "markdown") {
                respond(
                    request,
                    Response::from_string("事件时间线格式必须是 json 或 markdown")
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let state = state.read().unwrap();
            match build_event_timeline(&state.store.entries, state.bookmarks.all(), &filter) {
                Ok(timeline) if format == "markdown" => respond(
                    request,
                    text_response(
                        render_event_timeline_markdown(&timeline),
                        "text/markdown; charset=utf-8",
                    ),
                ),
                Ok(timeline) => respond(request, json_response(&timeline)),
                Err(error) => respond(
                    request,
                    Response::from_string(error).with_status_code(StatusCode(400)),
                ),
            }
        }
        (Method::Get, "/api/request-trail" | "/api/request-timeline") => {
            let Some(request_id) = query.get("id").filter(|value| !value.trim().is_empty()) else {
                respond(
                    request,
                    Response::from_string("请提供请求编号参数 id")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };
            let pattern = query.get("pattern").filter(|value| !value.is_empty());
            let kind = query.get("kind").filter(|value| !value.is_empty());
            let field = query
                .get("field")
                .map(|value| value.trim())
                .filter(|value| !value.is_empty());
            if field.is_some() && (pattern.is_some() || kind.is_some()) {
                respond(
                    request,
                    Response::from_string("参数 field 不能与 kind 或 pattern 同时使用")
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            if pattern.is_some() && kind.is_some() {
                respond(
                    request,
                    Response::from_string("参数 pattern 与 kind 不能同时使用")
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let state = state.read().unwrap();
            let timeline = if let Some(field) = field {
                Ok(logloom::request_threads::build_request_thread(
                    &state.store,
                    field,
                    request_id,
                ))
            } else if let Some(pattern) = pattern {
                logloom::request_trail::build_request_trail(&state.store, request_id, Some(pattern))
                    .map_err(|error| format!("请求编号提取正则无效：{error}"))
            } else if let Some(kind) = kind {
                match kind.parse::<logloom::request_timeline::RequestIdentifierKind>() {
                    Ok(kind) => Ok(logloom::request_timeline::build_request_timeline_for(
                        &state.store,
                        &logloom::request_timeline::RequestIdentifier {
                            kind,
                            value: request_id.clone(),
                        },
                    )),
                    Err(_) => Err("参数 kind 必须是 request_id 或 trace_id".to_string()),
                }
            } else {
                Ok(logloom::request_timeline::build_request_timeline(
                    &state.store,
                    request_id,
                ))
            };
            match timeline {
                Ok(timeline) => respond(request, json_response(&timeline)),
                Err(error) => respond(
                    request,
                    Response::from_string(error).with_status_code(StatusCode(400)),
                ),
            }
        }
        (Method::Get, "/api/request-context") => {
            let Some(request_id) = query.get("id").filter(|value| !value.trim().is_empty()) else {
                respond(
                    request,
                    Response::from_string("请提供请求编号参数 id")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };
            let Some(kind) = query
                .get("kind")
                .filter(|value| !value.trim().is_empty())
                .and_then(|value| {
                    value
                        .parse::<logloom::request_timeline::RequestIdentifierKind>()
                        .ok()
                })
            else {
                respond(
                    request,
                    Response::from_string("参数 kind 必须是 request_id 或 trace_id")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };
            let state = state.read().unwrap();
            let context = logloom::request_timeline::build_request_context(
                &state.store,
                &logloom::request_timeline::RequestIdentifier {
                    kind,
                    value: request_id.clone(),
                },
            );
            respond(request, json_response(&context));
        }
        (Method::Get, "/api/meta") => {
            let state = state.read().unwrap();
            let mut source_counts = HashMap::new();
            for entry in &state.store.entries {
                *source_counts.entry(entry.source.as_str()).or_insert(0) += 1;
            }
            let body = json!({
                "sources": state.sources.iter().map(|source| json!({
                    "name": source,
                    "count": source_counts.get(source.as_str()).copied().unwrap_or(0),
                })).collect::<Vec<_>>(),
                "count": state.store.entries.len(),
                "levels": state.store.level_counts(),
                "keywords": state.store.keyword_counts(),
            });
            respond(request, json_response(&body));
        }
        (Method::Get, "/api/level-insights") => {
            let optional = |key: &str| query.get(key).filter(|value| !value.is_empty());
            let from = optional("from").map(String::as_str);
            let to = optional("to").map(String::as_str);
            for (name, value) in [("from", from), ("to", to)] {
                if value
                    .is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none())
                {
                    respond(
                        request,
                        Response::from_string(format!("{name} 时间格式无效"))
                            .with_status_code(StatusCode(400)),
                    );
                    return;
                }
            }
            let source = optional("source").map(String::as_str);
            let buckets = optional("buckets")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(24)
                .clamp(1, 240);
            let state = state.read().unwrap();
            let summary = level_insights(&state.store.entries, source, from, to, buckets);
            respond(request, json_response(&summary));
        }
        (Method::Get, "/api/field-stats") => {
            let Some(field) = query
                .get("field")
                .filter(|value| !value.trim().is_empty())
                .cloned()
            else {
                respond(
                    request,
                    Response::from_string("请提供字段参数 field").with_status_code(StatusCode(400)),
                );
                return;
            };
            let optional = |key: &str| query.get(key).filter(|value| !value.is_empty()).cloned();
            let from = optional("from");
            let to = optional("to");
            for (name, value) in [("from", from.as_deref()), ("to", to.as_deref())] {
                if value.is_some_and(|value| parse_timestamp(value).is_none()) {
                    respond(
                        request,
                        Response::from_string(format!("{name} 时间格式无效"))
                            .with_status_code(StatusCode(400)),
                    );
                    return;
                }
            }
            let filter = FieldStatsFilter {
                field,
                value: None,
                source: optional("source"),
                from,
                to,
            };
            let state = state.read().unwrap();
            let report = field_stats_report(&state.store.entries, &filter);
            respond(request, json_response(&report));
        }
        (Method::Post, "/api/import") => {
            #[derive(Deserialize)]
            struct ImportRequest {
                name: String,
                content: String,
            }

            let mut body = String::new();
            if let Err(error) = request.as_reader().read_to_string(&mut body) {
                respond(
                    request,
                    Response::from_string(format!("读取日志内容失败：{error}"))
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let input = match serde_json::from_str::<ImportRequest>(&body) {
                Ok(input) => input,
                Err(error) => {
                    respond(
                        request,
                        Response::from_string(format!("导入请求格式错误：{error}"))
                            .with_status_code(StatusCode(400)),
                    );
                    return;
                }
            };
            let name = if input.name.trim().is_empty() {
                "本地日志".to_string()
            } else {
                input.name.trim().to_string()
            };
            let mut state = state.write().unwrap();
            let mut source = name.clone();
            let mut suffix = 2;
            while state.sources.contains(&source) {
                source = format!("{name} ({suffix})");
                suffix += 1;
            }
            let first_entry = state.store.entries.len();
            if let Err(error) = state
                .store
                .load_reader(BufReader::new(Cursor::new(input.content)), source.clone())
            {
                respond(
                    request,
                    Response::from_string(format!("解析日志失败：{error}"))
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let count = state.store.entries.len() - first_entry;
            state.sources.push(source.clone());
            respond(
                request,
                json_response(&json!({"source": source, "count": count})),
            );
        }
        (Method::Get, "/api/compare") => {
            let baseline = query
                .get("baseline")
                .map(String::as_str)
                .unwrap_or_default();
            let candidate = query
                .get("candidate")
                .map(String::as_str)
                .unwrap_or_default();
            let normalize_dynamic = query
                .get("normalize")
                .is_none_or(|value| value != "0" && !value.eq_ignore_ascii_case("false"));
            let state = state.read().unwrap();
            if baseline == candidate
                || !state.sources.iter().any(|source| source == baseline)
                || !state.sources.iter().any(|source| source == candidate)
            {
                respond(
                    request,
                    Response::from_string("请选择两个不同的已载入日志来源")
                        .with_status_code(StatusCode(400)),
                );
                return;
            }

            let left_entries = state
                .store
                .entries
                .iter()
                .filter(|entry| entry.source == baseline)
                .cloned()
                .collect::<Vec<_>>();
            let right_entries = state
                .store
                .entries
                .iter()
                .filter(|entry| entry.source == candidate)
                .cloned()
                .collect::<Vec<_>>();
            let comparison = compare_entries_with_sources(
                &left_entries,
                &right_entries,
                baseline,
                candidate,
                normalize_dynamic,
            );
            let groups = comparison
                .groups
                .iter()
                .map(|group| {
                    json!({
                        "kind": group.kind,
                        "level": group.level,
                        "message": group.message,
                        "normalized_message": group.normalized_message,
                        "left_count": group.left_count,
                        "right_count": group.right_count,
                        "left_entries": group.left_entries,
                        "right_entries": group.right_entries,
                    })
                })
                .collect::<Vec<_>>();
            respond(
                request,
                json_response(&json!({
                    "left_source": comparison.left_source,
                    "right_source": comparison.right_source,
                    "counts": comparison.counts,
                    "groups": groups,
                })),
            );
        }
        (Method::Get, "/api/error-window-compare") => {
            let Some(before_from) = query.get("before_from") else {
                respond(
                    request,
                    Response::from_string("缺少必需参数 before_from")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };
            let Some(before_to) = query.get("before_to") else {
                respond(
                    request,
                    Response::from_string("缺少必需参数 before_to")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };
            let Some(after_from) = query.get("after_from") else {
                respond(
                    request,
                    Response::from_string("缺少必需参数 after_from")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };
            let Some(after_to) = query.get("after_to") else {
                respond(
                    request,
                    Response::from_string("缺少必需参数 after_to")
                        .with_status_code(StatusCode(400)),
                );
                return;
            };

            let source = query.get("source");
            let state = state.read().unwrap();
            if source.is_some_and(|source| {
                source.trim().is_empty() || !state.sources.iter().any(|loaded| loaded == source)
            }) {
                respond(
                    request,
                    Response::from_string("指定的日志来源尚未载入")
                        .with_status_code(StatusCode(400)),
                );
                return;
            }

            let comparison = logloom::log_comparison::compare_error_windows(
                &state.store.entries,
                source.map(String::as_str),
                &logloom::log_comparison::ComparisonWindow {
                    from: before_from.clone(),
                    to: before_to.clone(),
                },
                &logloom::log_comparison::ComparisonWindow {
                    from: after_from.clone(),
                    to: after_to.clone(),
                },
            );
            match comparison {
                Ok(comparison) => respond(request, json_response(&comparison)),
                Err(error) => respond(
                    request,
                    Response::from_string(format!("错误窗口无效：{error}"))
                        .with_status_code(StatusCode(400)),
                ),
            }
        }
        (Method::Get, "/api/search") => {
            let state = state.read().unwrap();
            let filter = search_filter(&query);
            let summary_filter = query.get("summary").filter(|value| !value.is_empty());
            let error_group_level = query.get("error_level").filter(|value| !value.is_empty());
            let error_group_message = query.get("error_message").filter(|value| !value.is_empty());
            if error_group_level.is_some() != error_group_message.is_some() {
                respond(
                    request,
                    Response::from_string("错误分组筛选需要同时提供 error_level 和 error_message")
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let (_, results) =
                event_aware_search(&state.store, &filter, summary_filter.map(String::as_str));
            let selected_ids = query.get("ids").map(|value| {
                value
                    .split(',')
                    .filter_map(|id| id.parse::<usize>().ok())
                    .collect::<HashSet<_>>()
            });
            let only_untimestamped = untimestamped_only(&query);
            let results = results
                .into_iter()
                .filter(|result| {
                    let group_matches = match (error_group_level, error_group_message) {
                        (Some(level), Some(message)) => {
                            result_matches_error_group(&state.store, result, level, message)
                        }
                        _ => true,
                    };
                    let selected = selected_ids
                        .as_ref()
                        .is_none_or(|ids| search_result_matches_ids(result, ids));
                    let result_id = result
                        .get("id")
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|id| usize::try_from(id).ok());
                    let timestamp_matches = !only_untimestamped
                        || result_id
                            .and_then(|id| state.store.entries.get(id))
                            .is_some_and(is_untimestamped);
                    group_matches && selected && timestamp_matches
                })
                .collect::<Vec<_>>();
            let total = results.len();
            let offset = query
                .get("offset")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            let limit = query
                .get("limit")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(100)
                .min(1000);
            let results = results
                .into_iter()
                .skip(offset)
                .take(limit)
                .collect::<Vec<_>>();
            respond(
                request,
                json_response(&json!({"total": total, "results": results})),
            );
        }
        (Method::Get, "/api/error-groups") => {
            let state = state.read().unwrap();
            let (report, filter) = filtered_error_group_report(&state.store, &query);
            respond(
                request,
                json_response(&json!({
                    "total": report.total,
                    "total_groups": report.total_groups,
                    "total_entries": report.total_entries,
                    "filters": error_group_filter_metadata(&filter),
                    "groups": report.groups,
                })),
            );
        }
        (Method::Get, "/api/error-message-rankings") => {
            let state = state.read().unwrap();
            let (report, filter) = filtered_error_message_ranking_report(&state.store, &query);
            respond(
                request,
                json_response(&json!({
                    "total": report.total,
                    "total_entries": report.total_entries,
                    "filters": error_group_filter_metadata(&filter),
                    "rankings": report.rankings,
                })),
            );
        }
        (Method::Get, "/api/error-groups/report") => {
            let format = query.get("format").map(String::as_str).unwrap_or("json");
            if !matches!(format, "json" | "html") {
                respond(
                    request,
                    Response::from_string("错误分组报告格式必须是 json 或 html")
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let state = state.read().unwrap();
            let (entries, filter) = filtered_error_group_entries(&state.store, &query);
            let export = error_group_export(&entries, &filter);
            if format == "html" {
                respond(
                    request,
                    text_response(
                        render_error_group_export_html(&export),
                        "text/html; charset=utf-8",
                    ),
                );
            } else {
                respond(request, json_response(&export));
            }
        }
        (Method::Get, "/api/events") => {
            let state = state.read().unwrap();
            let events = events_from_store(&state.store);
            let source_filter = query.get("source").filter(|value| !value.is_empty());
            let summary_filter = query.get("summary").filter(|value| !value.is_empty());
            let source_events = events
                .iter()
                .filter(|event| source_filter.is_none_or(|source| event.source == *source))
                .collect::<Vec<_>>();
            let counts = event_summary_counts_refs(&source_events);
            let mut summaries = counts
                .iter()
                .map(|(summary, count)| {
                    let event = source_events
                        .iter()
                        .find(|event| event.summary == **summary)
                        .expect("summary count is derived from these events");
                    json!({
                        "summary": summary,
                        "error_type": event.error_type,
                        "count": count,
                    })
                })
                .collect::<Vec<_>>();
            summaries.sort_by(|left, right| {
                right["count"]
                    .as_u64()
                    .cmp(&left["count"].as_u64())
                    .then_with(|| left["summary"].as_str().cmp(&right["summary"].as_str()))
            });
            let line_to_id = entry_ids_by_source_line(&state.store);
            let filtered = source_events
                .iter()
                .filter(|event| summary_filter.is_none_or(|summary| event.summary == *summary))
                .map(|event| {
                    event_value(
                        event,
                        &line_to_id,
                        counts.get(&event.summary).copied().unwrap_or(0),
                    )
                })
                .collect::<Vec<_>>();
            respond(
                request,
                json_response(&json!({
                    "total": filtered.len(),
                    "summaries": summaries,
                    "events": filtered,
                })),
            );
        }
        (Method::Get, "/api/saved-searches") => {
            let state = state.read().unwrap();
            respond(
                request,
                json_response(&json!({"results": state.saved_searches.all()})),
            );
        }
        (Method::Post, "/api/saved-searches") => {
            #[derive(Deserialize)]
            struct SavedSearchRequest {
                name: String,
                #[serde(default, alias = "q")]
                query: String,
                #[serde(default)]
                level: Option<String>,
                #[serde(default)]
                source: Option<String>,
                #[serde(default)]
                from: Option<String>,
                #[serde(default)]
                to: Option<String>,
                #[serde(default)]
                field: Option<String>,
                #[serde(default)]
                value: Option<String>,
            }

            let mut body = String::new();
            if let Err(error) = request.as_reader().read_to_string(&mut body) {
                respond(
                    request,
                    Response::from_string(format!("读取已保存搜索失败：{error}"))
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let input = match serde_json::from_str::<SavedSearchRequest>(&body) {
                Ok(input) => input,
                Err(error) => {
                    respond(
                        request,
                        Response::from_string(format!("已保存搜索请求格式错误：{error}"))
                            .with_status_code(StatusCode(400)),
                    );
                    return;
                }
            };
            let mut state = state.write().unwrap();
            let filter = SearchFilter {
                query: input.query,
                level: input.level,
                source: input.source,
                from: input.from,
                to: input.to,
                field: input.field,
                value: input.value,
            };
            match state
                .saved_searches
                .create_from_filter(&input.name, &filter)
            {
                Ok(search) => respond(request, json_response(&json!({"search": search}))),
                Err(error) => respond(
                    request,
                    Response::from_string(format!("保存搜索失败：{error}"))
                        .with_status_code(StatusCode(400)),
                ),
            }
        }
        (Method::Post, path)
            if path.starts_with("/api/saved-searches/") && path.ends_with("/run") =>
        {
            let id = path
                .trim_start_matches("/api/saved-searches/")
                .trim_end_matches("/run");
            let id = decode_component(id);
            let state = state.read().unwrap();
            let Some(saved) = state.saved_searches.get(&id) else {
                respond(
                    request,
                    Response::from_string("找不到已保存搜索").with_status_code(StatusCode(404)),
                );
                return;
            };
            let search = saved.clone();
            let empty_results = Vec::new();
            let (status, total, results, message) = if !search.has_conditions() {
                (
                    "empty_filter",
                    0,
                    empty_results,
                    "这条保存的搜索没有有效条件".to_string(),
                )
            } else if search
                .source
                .as_deref()
                .is_some_and(|source| !state.sources.iter().any(|loaded| loaded == source))
            {
                let source = search.source.as_deref().unwrap_or_default();
                (
                    "missing_source",
                    0,
                    empty_results,
                    format!("保存的来源尚未载入：{source}"),
                )
            } else {
                let filter = search.to_filter();
                let (total, results) = event_aware_search(&state.store, &filter, None);
                if total == 0 {
                    (
                        "no_results",
                        total,
                        results,
                        "没有找到匹配的日志".to_string(),
                    )
                } else {
                    (
                        "ok",
                        total,
                        results,
                        format!("已运行“{}”，命中 {total} 条日志", search.name),
                    )
                }
            };
            respond(
                request,
                json_response(&json!({
                    "status": status,
                    "total": total,
                    "results": results,
                    "search": search,
                    "message": message,
                })),
            );
        }
        (Method::Patch, path) if path.starts_with("/api/saved-searches/") => {
            #[derive(Deserialize)]
            struct RenameRequest {
                name: String,
            }

            let id = decode_component(path.trim_start_matches("/api/saved-searches/"));
            let mut body = String::new();
            if let Err(error) = request.as_reader().read_to_string(&mut body) {
                respond(
                    request,
                    Response::from_string(format!("读取搜索名称失败：{error}"))
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let input = match serde_json::from_str::<RenameRequest>(&body) {
                Ok(input) => input,
                Err(error) => {
                    respond(
                        request,
                        Response::from_string(format!("搜索名称请求格式错误：{error}"))
                            .with_status_code(StatusCode(400)),
                    );
                    return;
                }
            };
            let mut state = state.write().unwrap();
            match state.saved_searches.rename(&id, &input.name) {
                Ok(Some(search)) => respond(request, json_response(&json!({"search": search}))),
                Ok(None) => respond(
                    request,
                    Response::from_string("找不到已保存搜索").with_status_code(StatusCode(404)),
                ),
                Err(error) => respond(
                    request,
                    Response::from_string(format!("重命名搜索失败：{error}"))
                        .with_status_code(StatusCode(400)),
                ),
            }
        }
        (Method::Delete, path) if path.starts_with("/api/saved-searches/") => {
            let id = decode_component(path.trim_start_matches("/api/saved-searches/"));
            let mut state = state.write().unwrap();
            match state.saved_searches.remove(&id) {
                Ok(true) => respond(request, json_response(&json!({"deleted": true}))),
                Ok(false) => respond(
                    request,
                    Response::from_string("找不到已保存搜索").with_status_code(StatusCode(404)),
                ),
                Err(error) => respond(
                    request,
                    Response::from_string(format!("删除搜索失败：{error}"))
                        .with_status_code(StatusCode(500)),
                ),
            }
        }
        (Method::Get, "/api/context") => {
            let state = state.read().unwrap();
            let id = query
                .get("id")
                .and_then(|value| value.parse::<usize>().ok());
            let before = query
                .get("before")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(5)
                .min(100);
            let after = query
                .get("after")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(5)
                .min(100);
            let response = id.and_then(|id| {
                let entry = state.store.entries.get(id)?;
                let current_generation = state
                    .source_generations
                    .get(&entry.source)
                    .copied()
                    .unwrap_or(entry.file_generation);
                Some(if current_generation != entry.file_generation {
                    json!({
                        "results": [],
                        "available": false,
                        "message": "该日志位置已不可用，无法可靠读取上下文。"
                    })
                } else {
                    json!({"results": state.store.context(id, before, after)})
                })
            });
            if let Some(response) = response {
                respond(request, json_response(&response));
            } else {
                let source_line = query.get("source").and_then(|source| {
                    query
                        .get("line_number")
                        .or_else(|| query.get("line"))?
                        .parse::<usize>()
                        .ok()
                        .map(|line_number| (source.as_str(), line_number))
                });
                let results = source_line.and_then(|(source, line_number)| {
                    context_for_line(&state.store, source, line_number, before, after)
                });
                let unavailable =
                    results.as_ref().is_some_and(|results| {
                        results.iter().any(|entry| {
                            state
                                .source_generations
                                .get(&entry.source)
                                .is_some_and(|generation| *generation != entry.file_generation)
                        })
                    }) || source_line.is_some_and(|(source, line_number)| {
                        results.is_none()
                            && state.store.entries.iter().any(|entry| {
                                entry.source == source && entry.line_number == line_number
                            })
                    });
                if unavailable {
                    respond(
                        request,
                        json_response(&json!({
                            "results": [],
                            "available": false,
                            "message": "该日志位置已不可用，无法可靠读取上下文。"
                        })),
                    );
                } else {
                    respond(
                        request,
                        json_response(&json!({"results": results.unwrap_or_default()})),
                    );
                }
            }
        }
        (Method::Get, "/api/tail") => {
            let after = query
                .get("after")
                .and_then(|value| value.parse::<isize>().ok())
                .unwrap_or(-1);
            let limit = query
                .get("limit")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(1000)
                .clamp(1, 1000);
            let ack_generation = query
                .get("ack_generation")
                .and_then(|value| value.parse::<u64>().ok());
            let mut state = state.write().unwrap();
            acknowledge_tailer_events(&mut state.tailers, ack_generation);
            let (results, next_after, has_more) = tail_page(&state.store, after, limit);
            let tailers = state
                .tailers
                .iter()
                .map(|tailer| {
                    json!({
                        "source": tailer.source,
                        "status": tailer.status,
                        "offset": tailer.offset,
                        "event": tailer.event,
                    })
                })
                .collect::<Vec<_>>();
            respond(
                request,
                json_response(&json!({
                    "results": results,
                    "next_after": next_after,
                    "has_more": has_more,
                    "tailers": tailers,
                })),
            );
        }
        (Method::Get, "/api/export") => {
            let format = query.get("format").map(String::as_str).unwrap_or("csv");
            if !matches!(format, "csv" | "jsonl") {
                respond(
                    request,
                    Response::from_string("format must be csv or jsonl")
                        .with_status_code(StatusCode(400)),
                );
                return;
            }

            let state = state.read().unwrap();
            let filter = search_filter(&query);
            let summary_filter = query.get("summary").filter(|value| !value.is_empty());
            let allowed_event_ids = summary_filter.map(|summary| {
                let (_, results) = event_aware_search(&state.store, &filter, Some(summary));
                results
                    .iter()
                    .flat_map(|result| {
                        let mut ids = Vec::new();
                        if let Some(id) = result
                            .get("id")
                            .and_then(serde_json::Value::as_u64)
                            .and_then(|id| usize::try_from(id).ok())
                        {
                            ids.push(id);
                        }
                        if let Some(lines) = result
                            .get("event")
                            .and_then(|event| event.get("lines"))
                            .and_then(serde_json::Value::as_array)
                        {
                            ids.extend(lines.iter().filter_map(|line| {
                                line.get("id")
                                    .and_then(serde_json::Value::as_u64)
                                    .and_then(|id| usize::try_from(id).ok())
                            }));
                        }
                        ids
                    })
                    .collect::<HashSet<_>>()
            });
            let entries = filtered_search_ids(&state.store, &query)
                .into_iter()
                .filter(|id| {
                    allowed_event_ids
                        .as_ref()
                        .is_none_or(|allowed| allowed.contains(id))
                })
                .filter_map(|id| state.store.entries.get(id))
                .collect::<Vec<_>>();
            let (body, content_type, filename) = match format {
                "csv" => (
                    render_csv(&entries),
                    "text/csv; charset=utf-8",
                    "logloom-results.csv",
                ),
                "jsonl" => match render_jsonl(&entries) {
                    Ok(body) => (
                        body,
                        "application/x-ndjson; charset=utf-8",
                        "logloom-results.jsonl",
                    ),
                    Err(error) => {
                        respond(
                            request,
                            Response::from_string(format!("failed to serialize JSONL: {error}"))
                                .with_status_code(StatusCode(500)),
                        );
                        return;
                    }
                },
                _ => unreachable!("export format was validated above"),
            };
            let response = text_response(body, content_type).with_header(
                Header::from_bytes(
                    "Content-Disposition",
                    format!("attachment; filename={filename}"),
                )
                .unwrap(),
            );
            respond(request, response);
        }
        (Method::Get, "/api/diagnostic-export") => {
            let parse_context =
                |key: &str| query.get(key).map_or(Ok(5), |value| value.parse::<usize>());
            let (before, after) = match (parse_context("before"), parse_context("after")) {
                (Ok(before), Ok(after)) if before <= 100 && after <= 100 => (before, after),
                _ => {
                    respond(
                        request,
                        Response::from_string("前后文窗口必须是 0 到 100 之间的整数")
                            .with_status_code(StatusCode(400)),
                    );
                    return;
                }
            };

            let state = state.read().unwrap();
            let filter = search_filter(&query);
            let summary_filter = query.get("summary").filter(|value| !value.is_empty());
            let allowed_event_ids = summary_filter.map(|summary| {
                let (_, results) = event_aware_search(&state.store, &filter, Some(summary));
                results
                    .iter()
                    .flat_map(|result| {
                        let mut ids = Vec::new();
                        if let Some(id) = result
                            .get("id")
                            .and_then(serde_json::Value::as_u64)
                            .and_then(|id| usize::try_from(id).ok())
                        {
                            ids.push(id);
                        }
                        if let Some(lines) = result
                            .get("event")
                            .and_then(|event| event.get("lines"))
                            .and_then(serde_json::Value::as_array)
                        {
                            ids.extend(lines.iter().filter_map(|line| {
                                line.get("id")
                                    .and_then(serde_json::Value::as_u64)
                                    .and_then(|id| usize::try_from(id).ok())
                            }));
                        }
                        ids
                    })
                    .collect::<HashSet<_>>()
            });
            let only_untimestamped = untimestamped_only(&query);
            let matching_ids = filtered_search_ids(&state.store, &query)
                .into_iter()
                .filter(|id| {
                    allowed_event_ids
                        .as_ref()
                        .is_none_or(|allowed| allowed.contains(id))
                })
                .collect::<Vec<_>>();
            let mut export = build_diagnostic_export_from_ids(
                &state.store,
                &filter,
                matching_ids,
                before,
                after,
            );
            export.conditions.summary = summary_filter.cloned();
            export.conditions.untimestamped_only = only_untimestamped;
            export.conditions.error_level = query
                .get("error_level")
                .filter(|value| !value.is_empty())
                .cloned();
            export.conditions.error_message = query
                .get("error_message")
                .filter(|value| !value.is_empty())
                .cloned();
            let markdown = render_markdown(&export);
            let response = text_response(markdown, "text/markdown; charset=utf-8").with_header(
                Header::from_bytes(
                    "Content-Disposition",
                    "attachment; filename=logloom-diagnostic.md",
                )
                .unwrap(),
            );
            respond(request, response);
        }
        (Method::Get, "/api/bookmarks") => {
            let state = state.read().unwrap();
            let filter = BookmarkFilter {
                source: query
                    .get("source")
                    .filter(|value| !value.is_empty())
                    .cloned(),
                level: query
                    .get("level")
                    .filter(|value| !value.is_empty())
                    .cloned(),
                query: query.get("q").cloned().unwrap_or_default(),
            };
            let results = state.bookmarks.query(&filter);
            respond(
                request,
                json_response(&json!({"total": results.len(), "results": results})),
            );
        }
        (Method::Post, "/api/bookmarks") => {
            #[derive(Deserialize)]
            struct BookmarkRequest {
                id: usize,
                #[serde(default)]
                note: String,
            }

            let mut body = String::new();
            if let Err(error) = request.as_reader().read_to_string(&mut body) {
                respond(
                    request,
                    Response::from_string(format!("读取请求失败：{error}"))
                        .with_status_code(StatusCode(400)),
                );
                return;
            }
            let input = match serde_json::from_str::<BookmarkRequest>(&body) {
                Ok(input) => input,
                Err(error) => {
                    respond(
                        request,
                        Response::from_string(format!("书签请求格式错误：{error}"))
                            .with_status_code(StatusCode(400)),
                    );
                    return;
                }
            };
            let mut state = state.write().unwrap();
            let Some(entry) = state.store.entries.get(input.id).cloned() else {
                respond(
                    request,
                    Response::from_string("找不到对应日志行").with_status_code(StatusCode(404)),
                );
                return;
            };
            let context = state.store.context(input.id, 3, 3);
            let bookmark = Bookmark::from_entry(&entry, input.note, &context);
            if let Err(error) = state.bookmarks.upsert(bookmark.clone()) {
                respond(
                    request,
                    Response::from_string(format!("保存书签失败：{error}"))
                        .with_status_code(StatusCode(500)),
                );
                return;
            }
            respond(request, json_response(&json!({"bookmark": bookmark})));
        }
        (Method::Delete, "/api/bookmarks") => {
            let Some(id) = query.get("id") else {
                respond(
                    request,
                    Response::from_string("缺少书签 ID").with_status_code(StatusCode(400)),
                );
                return;
            };
            let mut state = state.write().unwrap();
            let result = if let Ok(entry_id) = id.parse::<usize>() {
                state
                    .store
                    .entries
                    .get(entry_id)
                    .map(|entry| (entry.source.clone(), entry.line_number))
                    .map_or(Ok(false), |(source, line_number)| {
                        state.bookmarks.remove_at(&source, line_number)
                    })
            } else {
                state.bookmarks.remove(id)
            };
            match result {
                Ok(removed) => {
                    respond(request, json_response(&json!({"removed": removed})));
                }
                Err(error) => respond(
                    request,
                    Response::from_string(format!("取消书签失败：{error}"))
                        .with_status_code(StatusCode(500)),
                ),
            }
        }
        (Method::Get, "/api/locate") => {
            let source = query.get("source").map(String::as_str).unwrap_or_default();
            let line_number = query
                .get("line_number")
                .and_then(|value| value.parse::<usize>().ok());
            let state = state.read().unwrap();
            let entry = line_number.and_then(|line_number| {
                state
                    .store
                    .entries
                    .iter()
                    .find(|entry| entry.source == source && entry.line_number == line_number)
            });
            if let Some(entry) = entry {
                respond(request, json_response(&json!({"entry": entry})));
            } else {
                respond(
                    request,
                    Response::from_string("找不到对应日志行").with_status_code(StatusCode(404)),
                );
            }
        }
        _ => respond(
            request,
            Response::from_string("未找到页面").with_status_code(StatusCode(404)),
        ),
    }
}

fn search_filter(query: &HashMap<String, String>) -> SearchFilter {
    let optional = |key: &str| query.get(key).filter(|value| !value.is_empty()).cloned();
    SearchFilter {
        query: query.get("q").cloned().unwrap_or_default(),
        level: optional("level"),
        source: optional("source"),
        from: optional("from"),
        to: optional("to"),
        field: optional("field"),
        value: optional("value"),
    }
}

fn result_matches_error_group(
    store: &LogStore,
    result: &serde_json::Value,
    level: &str,
    normalized_message: &str,
) -> bool {
    let mut ids = Vec::new();
    if let Some(id) = result
        .get("id")
        .and_then(serde_json::Value::as_u64)
        .and_then(|id| usize::try_from(id).ok())
    {
        ids.push(id);
    }
    if let Some(lines) = result
        .get("event")
        .and_then(|event| event.get("lines"))
        .and_then(serde_json::Value::as_array)
    {
        ids.extend(lines.iter().filter_map(|line| {
            line.get("id")
                .and_then(serde_json::Value::as_u64)
                .and_then(|id| usize::try_from(id).ok())
        }));
    }
    ids.into_iter().any(|id| {
        store
            .entries
            .get(id)
            .is_some_and(|entry| matches_error_group(entry, level, normalized_message))
    })
}

fn search_result_matches_ids(result: &serde_json::Value, selected_ids: &HashSet<usize>) -> bool {
    result
        .get("id")
        .and_then(serde_json::Value::as_u64)
        .and_then(|id| usize::try_from(id).ok())
        .is_some_and(|id| selected_ids.contains(&id))
        || result
            .get("event")
            .and_then(|event| event.get("lines"))
            .and_then(serde_json::Value::as_array)
            .is_some_and(|lines| {
                lines.iter().any(|line| {
                    line.get("id")
                        .and_then(serde_json::Value::as_u64)
                        .and_then(|id| usize::try_from(id).ok())
                        .is_some_and(|id| selected_ids.contains(&id))
                })
            })
}

fn filtered_search_ids(store: &LogStore, query: &HashMap<String, String>) -> Vec<usize> {
    let selected_ids = query.get("ids").map(|value| {
        value
            .split(',')
            .filter_map(|id| id.parse::<usize>().ok())
            .collect::<HashSet<_>>()
    });
    let untimestamped_only = untimestamped_only(query);

    store
        .search(&search_filter(query))
        .into_iter()
        .filter(|id| {
            selected_ids
                .as_ref()
                .is_none_or(|selected_ids| selected_ids.contains(id))
                && match (
                    query.get("error_level").filter(|value| !value.is_empty()),
                    query.get("error_message").filter(|value| !value.is_empty()),
                ) {
                    (Some(level), Some(message)) => store
                        .entries
                        .get(*id)
                        .is_some_and(|entry| matches_error_group(entry, level, message)),
                    (None, None) => true,
                    _ => false,
                }
                && (!untimestamped_only || store.entries.get(*id).is_some_and(is_untimestamped))
        })
        .collect()
}

fn error_group_filter(query: &HashMap<String, String>) -> ErrorGroupFilter {
    let optional = |key: &str| query.get(key).filter(|value| !value.is_empty()).cloned();
    ErrorGroupFilter {
        service: optional("group_service"),
        level: optional("group_level"),
        from: optional("group_from"),
        to: optional("group_to"),
        ..ErrorGroupFilter::default()
    }
}

fn error_group_filter_metadata(filter: &ErrorGroupFilter) -> serde_json::Value {
    json!({
        "service": filter.service,
        "level": filter.level,
        "from": filter.from,
        "to": filter.to,
    })
}

fn filtered_error_group_entries(
    store: &LogStore,
    query: &HashMap<String, String>,
) -> (Vec<LogEntry>, ErrorGroupFilter) {
    let entries = filtered_search_ids(store, query)
        .into_iter()
        .filter_map(|id| store.entries.get(id).cloned())
        .collect::<Vec<_>>();
    (entries, error_group_filter(query))
}

fn filtered_error_group_report(
    store: &LogStore,
    query: &HashMap<String, String>,
) -> (ErrorGroupReport, ErrorGroupFilter) {
    let (entries, filter) = filtered_error_group_entries(store, query);
    (error_group_report(&entries, &filter), filter)
}

fn filtered_error_message_ranking_report(
    store: &LogStore,
    query: &HashMap<String, String>,
) -> (ErrorMessageRankingReport, ErrorGroupFilter) {
    let (entries, filter) = filtered_error_group_entries(store, query);
    (error_message_ranking_report(&entries, &filter), filter)
}

#[cfg(test)]
fn filtered_error_groups(
    store: &LogStore,
    query: &HashMap<String, String>,
) -> Vec<logloom::error_groups::ErrorGroup> {
    filtered_error_group_report(store, query).0.groups
}

fn untimestamped_only(query: &HashMap<String, String>) -> bool {
    query
        .get("untimestamped")
        .is_some_and(|value| matches!(value.as_str(), "1" | "true" | "yes"))
}

fn is_untimestamped(entry: &LogEntry) -> bool {
    entry
        .timestamp
        .as_deref()
        .and_then(parse_timestamp)
        .is_none()
}

fn timeline_filter(query: &HashMap<String, String>) -> SearchFilter {
    let optional = |key: &str| query.get(key).filter(|value| !value.is_empty()).cloned();
    SearchFilter {
        query: query.get("q").cloned().unwrap_or_default(),
        level: optional("level"),
        source: optional("source"),
        field: optional("field"),
        value: optional("value"),
        ..SearchFilter::default()
    }
}

fn event_timeline_filter(query: &HashMap<String, String>) -> Result<EventTimelineFilter, String> {
    let optional = |key: &str| query.get(key).filter(|value| !value.is_empty()).cloned();
    let window = query
        .get("window_seconds")
        .or_else(|| query.get("window"))
        .map(String::as_str)
        .unwrap_or("5m");
    let filter = EventTimelineFilter {
        window_seconds: parse_window_seconds(window)?,
        query: query
            .get("q")
            .or_else(|| query.get("query"))
            .cloned()
            .unwrap_or_default(),
        level: optional("level"),
        from: optional("from"),
        to: optional("to"),
    };
    for (name, value) in [
        ("from", filter.from.as_deref()),
        ("to", filter.to.as_deref()),
    ] {
        if value.is_some_and(|value| parse_timestamp(value).is_none()) {
            return Err(format!("{name} 时间格式无效"));
        }
    }
    if let (Some(from), Some(to)) = (filter.from.as_deref(), filter.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("from 不能晚于 to".to_string());
        }
    }
    Ok(filter)
}

fn filtered_error_timeline(
    store: &LogStore,
    query: &HashMap<String, String>,
) -> Result<ErrorTimeline, String> {
    let filter = error_timeline_filter(query)?;
    let entries = store
        .search(&search_filter(query))
        .into_iter()
        .filter_map(|id| store.entries.get(id).cloned())
        .collect::<Vec<_>>();
    build_error_timeline(&entries, &filter)
}

fn error_timeline_filter(query: &HashMap<String, String>) -> Result<ErrorTimelineFilter, String> {
    let optional = |key: &str| query.get(key).filter(|value| !value.is_empty()).cloned();
    let window = query
        .get("window")
        .or_else(|| query.get("window_seconds"))
        .map(String::as_str)
        .unwrap_or("5m");
    let filter = ErrorTimelineFilter {
        window_seconds: parse_window_seconds(window)?,
        source: optional("source"),
        service: optional("service"),
        level: optional("level"),
        from: optional("from"),
        to: optional("to"),
    };
    for (name, value) in [
        ("from", filter.from.as_deref()),
        ("to", filter.to.as_deref()),
    ] {
        if value.is_some_and(|value| parse_timestamp(value).is_none()) {
            return Err(format!("{name} 时间格式无效"));
        }
    }
    if let (Some(from), Some(to)) = (filter.from.as_deref(), filter.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("from 不能晚于 to".to_string());
        }
    }
    Ok(filter)
}

fn events_from_store(store: &LogStore) -> Vec<MultilineEvent> {
    let mut sources = Vec::<(String, Vec<(usize, String)>)>::new();
    let mut source_indexes = HashMap::<&str, usize>::new();
    for entry in &store.entries {
        let source_index = *source_indexes.entry(&entry.source).or_insert_with(|| {
            sources.push((entry.source.clone(), Vec::new()));
            sources.len() - 1
        });
        sources[source_index]
            .1
            .push((entry.line_number, entry.raw.clone()));
    }
    sources
        .into_iter()
        .flat_map(|(source, lines)| detect_numbered_events(source, &lines))
        .collect()
}

fn event_summary_counts<'a>(
    events: impl Iterator<Item = &'a MultilineEvent>,
) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for event in events {
        *counts.entry(event.summary.clone()).or_insert(0) += 1;
    }
    counts
}

fn event_summary_counts_refs(events: &[&MultilineEvent]) -> HashMap<String, usize> {
    event_summary_counts(events.iter().copied())
}

fn entry_ids_by_source_line(store: &LogStore) -> HashMap<(String, usize), usize> {
    store
        .entries
        .iter()
        .map(|entry| ((entry.source.clone(), entry.line_number), entry.id))
        .collect()
}

fn event_value(
    event: &MultilineEvent,
    line_to_id: &HashMap<(String, usize), usize>,
    occurrence_count: usize,
) -> serde_json::Value {
    let mut value = serde_json::to_value(event).unwrap_or_default();
    let lines = event
        .lines
        .iter()
        .map(|line| {
            let id = line_to_id
                .get(&(event.source.clone(), line.line_number))
                .copied();
            json!({
                "id": id,
                "line_number": line.line_number,
                "raw": &line.text,
                "text": &line.text,
            })
        })
        .collect::<Vec<_>>();
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "id".to_string(),
            line_to_id
                .get(&(event.source.clone(), event.start_line))
                .copied()
                .map_or(serde_json::Value::Null, |id| json!(id)),
        );
        object.insert("occurrence_count".to_string(), json!(occurrence_count));
        object.insert("lines".to_string(), json!(lines));
    }
    value
}

fn event_aware_search(
    store: &LogStore,
    filter: &SearchFilter,
    summary_filter: Option<&str>,
) -> (usize, Vec<serde_json::Value>) {
    let events = events_from_store(store);
    let counts = event_summary_counts(events.iter());
    let mut line_to_event = HashMap::<(String, usize), usize>::new();
    for (event_index, event) in events.iter().enumerate() {
        for line in &event.lines {
            line_to_event.insert((event.source.clone(), line.line_number), event_index);
        }
    }
    let line_to_id = entry_ids_by_source_line(store);
    let ids = store.search(filter);
    let mut results = Vec::new();
    let mut seen_events = HashSet::new();
    for id in ids {
        let Some(entry) = store.entries.get(id) else {
            continue;
        };
        if let Some(event_index) = line_to_event
            .get(&(entry.source.clone(), entry.line_number))
            .copied()
        {
            let event = &events[event_index];
            if summary_filter.is_some_and(|summary| event.summary != summary)
                || !seen_events.insert(event_index)
            {
                continue;
            }
            let Some(start_id) = line_to_id.get(&(event.source.clone(), event.start_line)) else {
                continue;
            };
            let Some(start_entry) = store.entries.get(*start_id) else {
                continue;
            };
            let mut result = serde_json::to_value(start_entry).unwrap_or_default();
            if let Some(object) = result.as_object_mut() {
                object.insert(
                    "event".to_string(),
                    event_value(
                        event,
                        &line_to_id,
                        counts.get(&event.summary).copied().unwrap_or(0),
                    ),
                );
                object.insert(
                    "occurrence_count".to_string(),
                    json!(counts.get(&event.summary).copied().unwrap_or(0)),
                );
            }
            results.push(result);
        } else if summary_filter.is_none() {
            results.push(serde_json::to_value(entry).unwrap_or_default());
        }
    }
    (results.len(), results)
}

fn parse_query(query: &str) -> HashMap<String, String> {
    query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            (decode_component(key), decode_component(value))
        })
        .collect()
}

fn decode_component(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                if let (Some(high), Some(low)) =
                    (hex_digit(bytes[index + 1]), hex_digit(bytes[index + 2]))
                {
                    decoded.push((high << 4) | low);
                    index += 3;
                } else {
                    decoded.push(bytes[index]);
                    index += 1;
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn json_response(value: &impl Serialize) -> Response<std::io::Cursor<Vec<u8>>> {
    let body = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    text_response(body, "application/json; charset=utf-8")
}

fn text_response(
    body: impl Into<String>,
    content_type: &str,
) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_string(body.into())
        .with_header(Header::from_bytes("Content-Type", content_type).unwrap())
}

fn respond(request: Request, response: Response<std::io::Cursor<Vec<u8>>>) {
    let _ = request.respond(response);
}

fn open_browser(url: &str) {
    #[cfg(target_os = "windows")]
    let result = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let result = Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let result = Command::new("xdg-open").arg(url).spawn();
    if result.is_err() {
        eprintln!("无法自动打开浏览器，请手动访问：{url}");
    }
}

#[cfg(test)]
mod tests {
    use super::{
        acknowledge_tailer_events, context_results, event_aware_search, filtered_error_groups,
        filtered_error_timeline, parse_options_from, search_result_matches_ids, tail_page,
        update_tailer_status, LogStore, TailerStatus,
    };
    use logloom::{live_tail::TailStatus, SearchFilter};
    use std::collections::{HashMap, HashSet};

    fn query(filters: &[(&str, &str)]) -> HashMap<String, String> {
        filters
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn context_options_keep_zero_defaults_and_accept_both_spellings() {
        let defaults = parse_options_from(Vec::new()).unwrap();
        assert_eq!(defaults.context_before, 0);
        assert_eq!(defaults.context_after, 0);

        let current_names = parse_options_from(vec![
            "--query".to_string(),
            "needle".to_string(),
            "--before-context".to_string(),
            "2".to_string(),
            "--after-context".to_string(),
            "3".to_string(),
        ])
        .unwrap();
        assert_eq!(current_names.context_before, 2);
        assert_eq!(current_names.context_after, 3);

        let legacy_names = parse_options_from(vec![
            "--query".to_string(),
            "needle".to_string(),
            "--context-before".to_string(),
            "4".to_string(),
            "--context-after".to_string(),
            "5".to_string(),
        ])
        .unwrap();
        assert_eq!(legacy_names.context_before, 4);
        assert_eq!(legacy_names.context_after, 5);
    }

    #[test]
    fn standard_input_source_avoids_file_source_labels() {
        assert_eq!(super::unique_stdin_source(&[]), "stdin");
        assert_eq!(
            super::unique_stdin_source(&["stdin".to_string()]),
            "stdin#1"
        );
        assert_eq!(
            super::unique_stdin_source(&["stdin".to_string(), "stdin#1".to_string()]),
            "stdin#2"
        );
    }

    #[test]
    fn context_results_deduplicate_matches_and_sort_by_source_lines() {
        let mut store = LogStore::new();
        store.append_line("api.log", 6, "after first");
        store.append_line("api.log", 5, "hit second");
        store.append_line("api.log", 3, "hit first");
        store.append_line("api.log", 4, "between");
        store.append_line("api.log", 1, "before first");
        store.append_line("worker.log", 8, "hit worker");
        store.append_line("worker.log", 7, "before worker");

        let matched_ids = store
            .search(&SearchFilter {
                query: "hit".to_string(),
                ..SearchFilter::default()
            })
            .into_iter()
            .collect::<HashSet<_>>();
        let results = context_results(&store, &matched_ids, 1, 1);

        assert_eq!(
            results
                .iter()
                .map(|(entry, is_match)| { (entry.source.as_str(), entry.line_number, *is_match) })
                .collect::<Vec<_>>(),
            [
                ("api.log", 1, false),
                ("api.log", 3, true),
                ("api.log", 4, false),
                ("api.log", 5, true),
                ("api.log", 6, false),
                ("worker.log", 7, false),
                ("worker.log", 8, true),
            ]
        );
    }

    #[test]
    fn context_results_keep_sources_and_file_generations_separate() {
        let mut store = LogStore::new();
        store.append_line_in_generation("api.log", 12, 0, "old hit");
        store.append_line("worker.log", 2, "worker hit");
        store.append_line_in_generation("api.log", 10, 0, "old before");
        store.append_line_in_generation("api.log", 3, 1, "new hit");
        store.append_line_in_generation("api.log", 1, 1, "new before");
        store.append_line("worker.log", 1, "worker before");

        let matched_ids = store
            .search(&SearchFilter {
                query: "hit".to_string(),
                ..SearchFilter::default()
            })
            .into_iter()
            .collect::<HashSet<_>>();
        let results = context_results(&store, &matched_ids, 1, 0);

        assert_eq!(
            results
                .iter()
                .map(|(entry, is_match)| {
                    (
                        entry.source.as_str(),
                        entry.file_generation,
                        entry.line_number,
                        *is_match,
                    )
                })
                .collect::<Vec<_>>(),
            [
                ("api.log", 0, 10, false),
                ("api.log", 0, 12, true),
                ("api.log", 1, 1, false),
                ("api.log", 1, 3, true),
                ("worker.log", 0, 1, false),
                ("worker.log", 0, 2, true),
            ]
        );
    }

    fn error_store() -> LogStore {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-10T09:00:00Z","level":"ERROR","msg":"ValueError: request_id=req-1 failed","owner":"blue"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-11T09:00:00Z","level":"ERROR","msg":"ValueError: request_id=req-2 failed","owner":"green"}"#,
        );
        store.append_line(
            "worker.log",
            1,
            r#"{"timestamp":"2026-12-11T10:00:00Z","level":"ERROR","msg":"ValueError: request_id=req-3 failed","owner":"green"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"level":"ERROR","msg":"ValueError: request_id=req-4 failed","owner":"green"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"timestamp":"2026-12-12T09:00:00Z","level":"FATAL","msg":"RuntimeError: request_id=req-5 failed","owner":"green"}"#,
        );
        store
    }

    #[test]
    fn tail_page_advances_cursor_without_skipping_rows() {
        let mut store = LogStore::new();
        for line_number in 1..=5 {
            store.append_line("api.log", line_number, format!("line {line_number}"));
        }

        let (first_page, next_after, has_more) = tail_page(&store, -1, 2);
        assert_eq!(
            first_page.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [0, 1]
        );
        assert_eq!(next_after, 1);
        assert!(has_more);

        let (second_page, next_after, has_more) = tail_page(&store, next_after, 2);
        assert_eq!(
            second_page.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [2, 3]
        );
        assert_eq!(next_after, 3);
        assert!(has_more);

        let (last_page, next_after, has_more) = tail_page(&store, next_after, 2);
        assert_eq!(
            last_page.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [4]
        );
        assert_eq!(next_after, 4);
        assert!(!has_more);

        let (empty_page, next_after, has_more) = tail_page(&store, next_after, 2);
        assert!(empty_page.is_empty());
        assert_eq!(next_after, 4);
        assert!(!has_more);
    }

    #[test]
    fn tail_page_caps_results_at_one_thousand_and_reports_more_rows() {
        let mut store = LogStore::new();
        for line_number in 1..=1005 {
            store.append_line("api.log", line_number, format!("line {line_number}"));
        }

        let (first_page, next_after, has_more) = tail_page(&store, -1, 5000);
        assert_eq!(first_page.len(), 1000);
        assert_eq!(first_page.first().map(|entry| entry.id), Some(0));
        assert_eq!(first_page.last().map(|entry| entry.id), Some(999));
        assert_eq!(next_after, 999);
        assert!(has_more);

        let (last_page, next_after, has_more) = tail_page(&store, next_after, 5000);
        assert_eq!(last_page.len(), 5);
        assert_eq!(last_page.first().map(|entry| entry.id), Some(1000));
        assert_eq!(last_page.last().map(|entry| entry.id), Some(1004));
        assert_eq!(next_after, 1004);
        assert!(!has_more);
    }

    #[test]
    fn event_search_matches_selected_ids_from_non_root_event_lines() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "Traceback (most recent call last):");
        store.append_line("api.log", 2, "  File \"worker.py\", line 8, in run");
        store.append_line("api.log", 3, "    return parse(value)");
        store.append_line("api.log", 4, "ValueError: bad value");

        let (_, results) = event_aware_search(
            &store,
            &SearchFilter {
                query: "ValueError: bad value".to_string(),
                ..SearchFilter::default()
            },
            None,
        );
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["id"], 0);
        assert_eq!(results[0]["event"]["lines"][3]["id"], 3);
        assert!(search_result_matches_ids(&results[0], &HashSet::from([3])));
        assert!(!search_result_matches_ids(&results[0], &HashSet::from([4])));
    }

    #[test]
    fn tailer_events_persist_until_matching_generation_is_acknowledged() {
        let tailer = TailerStatus {
            source: "api.log".to_string(),
            status: TailStatus::Watching,
            offset: 10,
            event: None,
        };
        let mut tailers = [tailer];
        let mut generation = 0;

        update_tailer_status(&mut tailers[0], TailStatus::Missing, 10, &mut generation);
        assert_eq!(generation, 1);
        update_tailer_status(&mut tailers[0], TailStatus::Missing, 12, &mut generation);
        update_tailer_status(&mut tailers[0], TailStatus::Watching, 12, &mut generation);
        assert_eq!(tailers[0].status, TailStatus::Watching);
        assert_eq!(tailers[0].offset, 12);
        assert_eq!(
            tailers[0].event.as_ref().map(|event| event.generation),
            Some(1)
        );
        assert_eq!(
            tailers[0].event.as_ref().map(|event| event.status.clone()),
            Some(TailStatus::Missing)
        );
        assert_eq!(
            tailers[0].event.as_ref().map(|event| event.offset),
            Some(10)
        );

        acknowledge_tailer_events(&mut tailers, None);
        assert!(tailers[0].event.is_some());
        acknowledge_tailer_events(&mut tailers, Some(0));
        assert!(tailers[0].event.is_some());
        acknowledge_tailer_events(&mut tailers, Some(1));
        assert!(tailers[0].event.is_none());

        update_tailer_status(&mut tailers[0], TailStatus::Missing, 12, &mut generation);
        acknowledge_tailer_events(&mut tailers, Some(1));
        assert_eq!(
            tailers[0].event.as_ref().map(|event| event.generation),
            Some(2)
        );
        acknowledge_tailer_events(&mut tailers, Some(2));
        assert!(tailers[0].event.is_none());
    }

    #[test]
    fn error_groups_are_aggregated_after_search_filters() {
        let store = error_store();

        let groups = filtered_error_groups(&store, &query(&[("source", "worker.log")]));
        assert_eq!(groups.len(), 1);
        assert_eq!(
            (groups[0].count, groups[0].first_id, groups[0].last_id),
            (1, 2, 2)
        );

        let groups = filtered_error_groups(&store, &query(&[("q", "req-2")]));
        assert_eq!(groups.len(), 1);
        assert_eq!(
            (groups[0].count, groups[0].first_id, groups[0].last_id),
            (1, 1, 1)
        );
        assert_eq!(
            groups[0]
                .entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            [1]
        );

        let groups = filtered_error_groups(&store, &query(&[("ids", "0,2")]));
        assert_eq!(groups.len(), 1);
        assert_eq!(
            (groups[0].count, groups[0].first_id, groups[0].last_id),
            (2, 0, 2)
        );
        assert_eq!(
            groups[0]
                .entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            [0, 2]
        );

        let groups = filtered_error_groups(&store, &query(&[("level", "FATAL")]));
        assert_eq!(groups.len(), 1);
        assert_eq!(
            (groups[0].count, groups[0].first_id, groups[0].last_id),
            (1, 4, 4)
        );

        let groups = filtered_error_groups(
            &store,
            &query(&[("from", "2026-12-11"), ("to", "2026-12-11")]),
        );
        assert_eq!(groups.len(), 1);
        assert_eq!(
            (groups[0].count, groups[0].first_id, groups[0].last_id),
            (2, 1, 2)
        );

        let groups =
            filtered_error_groups(&store, &query(&[("field", "owner"), ("value", "green")]));
        let value_error = groups
            .iter()
            .find(|group| group.error_type == "ValueError")
            .expect("matching ValueError group exists");
        assert_eq!(
            (value_error.count, value_error.first_id, value_error.last_id),
            (3, 1, 3)
        );

        let groups = filtered_error_groups(&store, &query(&[("untimestamped", "true")]));
        assert_eq!(groups.len(), 1);
        assert_eq!(
            (groups[0].count, groups[0].first_id, groups[0].last_id),
            (1, 3, 3)
        );
    }

    #[test]
    fn error_timeline_applies_keyword_search_before_aggregation() {
        let store = error_store();
        let timeline =
            filtered_error_timeline(&store, &query(&[("q", "VALUEERROR REQ-2")])).unwrap();

        assert_eq!(timeline.matched_count, 1);
        assert_eq!(timeline.timestamped_count, 1);
        assert_eq!(timeline.untimestamped_count, 0);
        assert_eq!(timeline.buckets.len(), 1);
        assert_eq!(timeline.buckets[0].count, 1);
        assert_eq!(timeline.buckets[0].records[0].source, "api.log");
        assert_eq!(timeline.buckets[0].records[0].line_number, 2);
        assert_eq!(timeline.buckets[0].records[0].raw, store.entries[1].raw);

        let timeline =
            filtered_error_timeline(&store, &query(&[("q", "no-matching-error")])).unwrap();
        assert_eq!(timeline.matched_count, 0);
        assert!(timeline.buckets.is_empty());
        assert!(timeline.untimestamped_records.is_empty());
    }

    #[test]
    fn error_timeline_applies_structured_field_search_before_aggregation() {
        let store = error_store();
        let timeline = filtered_error_timeline(
            &store,
            &query(&[("field", "OWNER"), ("value", "REEN")]),
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 4);
        assert_eq!(timeline.timestamped_count, 3);
        assert_eq!(timeline.untimestamped_count, 1);
        assert_eq!(
            timeline
                .buckets
                .iter()
                .flat_map(|bucket| &bucket.records)
                .map(|record| (record.source.as_str(), record.line_number))
                .collect::<Vec<_>>(),
            [("api.log", 2), ("worker.log", 1), ("api.log", 4)]
        );
        assert_eq!(timeline.untimestamped_records[0].line_number, 3);

        let timeline = filtered_error_timeline(
            &store,
            &query(&[("field", "owner"), ("value", "missing")]),
        )
        .unwrap();
        assert_eq!(timeline.matched_count, 0);
        assert!(timeline.buckets.is_empty());
        assert!(timeline.untimestamped_records.is_empty());
    }

    #[test]
    fn error_timeline_applies_source_and_level_search_filters() {
        let store = error_store();
        let timeline =
            filtered_error_timeline(&store, &query(&[("source", "worker.log")])).unwrap();
        assert_eq!(timeline.matched_count, 1);
        assert_eq!(timeline.buckets[0].records[0].source, "worker.log");
        assert_eq!(timeline.buckets[0].records[0].line_number, 1);
        assert_eq!(timeline.untimestamped_count, 0);

        let timeline =
            filtered_error_timeline(&store, &query(&[("level", "fatal")])).unwrap();
        assert_eq!(timeline.matched_count, 1);
        assert_eq!(timeline.buckets[0].records[0].line_number, 4);
        assert_eq!(timeline.buckets[0].records[0].level, "FATAL");

        let timeline = filtered_error_timeline(
            &store,
            &query(&[("source", "worker.log"), ("level", "fatal")]),
        )
        .unwrap();
        assert_eq!(timeline.matched_count, 0);
    }

    #[test]
    fn error_timeline_preserves_inclusive_time_search_boundaries() {
        let store = error_store();
        for bounds in [
            query(&[
                ("from", "2026-12-11T09:00:00Z"),
                ("to", "2026-12-11T10:00:00Z"),
            ]),
            query(&[("from", "2026-12-11"), ("to", "2026-12-11")]),
        ] {
            let timeline = filtered_error_timeline(&store, &bounds).unwrap();
            assert_eq!(timeline.matched_count, 2);
            assert_eq!(timeline.timestamped_count, 2);
            assert_eq!(timeline.untimestamped_count, 0);
            assert_eq!(
                timeline
                    .buckets
                    .iter()
                    .flat_map(|bucket| &bucket.records)
                    .map(|record| (record.source.as_str(), record.line_number))
                    .collect::<Vec<_>>(),
                [("api.log", 2), ("worker.log", 1)]
            );
        }

        let timeline = filtered_error_timeline(
            &store,
            &query(&[
                ("from", "2026-12-11T09:00:00Z"),
                ("to", "2026-12-11T09:00:00Z"),
            ]),
        )
        .unwrap();
        assert_eq!(timeline.matched_count, 1);
        assert_eq!(timeline.buckets[0].records[0].line_number, 2);
    }

    #[test]
    fn error_timeline_preserves_service_filter_with_search_filters() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-11T09:00:00Z","level":"ERROR","service":"api","msg":"request failed","owner":"green"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-11T09:00:00Z","level":"ERROR","service":"worker","msg":"request failed","owner":"green"}"#,
        );
        let timeline = filtered_error_timeline(
            &store,
            &query(&[
                ("service", " API "),
                ("q", "request"),
                ("field", "owner"),
                ("value", "green"),
            ]),
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 1);
        assert_eq!(timeline.buckets[0].records[0].line_number, 1);
        assert_eq!(timeline.buckets[0].records[0].raw, store.entries[0].raw);
    }

    #[test]
    fn error_timeline_rejects_invalid_filter_parameters() {
        let store = error_store();
        for filters in [
            query(&[("window", "0")]),
            query(&[("from", "invalid")]),
            query(&[("to", "invalid")]),
            query(&[("from", "2026-12-12"), ("to", "2026-12-11")]),
        ] {
            assert!(filtered_error_timeline(&store, &filters).is_err());
        }
    }
}
