//! 书签、请求轨迹与排查线索的命令行入口。
//!
//! 该模块只负责解析线索命令和呈现结果，书签的读写由
//! [`crate::BookmarkStore`] 完成。这样 CLI 与内嵌网页使用同一份数据文件。

use logloom::{
    context_window::context_for_line,
    diagnostic_exports::{build_diagnostic_export, render_markdown, SHARE_WARNING},
    error_groups::{
        error_group_export, error_group_report, error_message_ranking_report,
        render_error_group_export_html, ErrorGroupFilter, ErrorGroupReport,
        ErrorMessageRankingReport,
    },
    error_peaks::{build_error_peaks_with_filter, ErrorPeakGranularity, ErrorPeaksFilter},
    error_timeline::{build_error_timeline, ErrorTimeline, ErrorTimelineFilter},
    error_trend::{build_error_trend, ErrorTrendFilter},
    event_timeline::{
        build_event_timeline, parse_window_seconds, render_event_timeline_markdown,
        EventTimelineFilter,
    },
    field_stats::{field_stats_report, FieldStatsFilter, FieldStatsReport},
    live_tail::{render_tail_record, LiveTail},
    multiline_events::{detect_numbered_events, MultilineEvent},
    request_threads::build_request_thread,
    request_timeline::{
        build_request_timeline, build_request_timeline_for, render_request_timeline_markdown,
        RequestIdentifier, RequestIdentifierKind,
    },
    request_trace_html::render_request_trail_html,
    request_trail::build_request_trail,
    run_comparison::{
        compare_files_with_normalization, ChangeCounts, ChangeKind, RunComparison,
        RunComparisonGroup,
    },
    Bookmark, BookmarkFilter, BookmarkStore, LogEntry, LogStore, SavedSearch, SavedSearchStore,
    SearchFilter,
};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as FmtWrite;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread;
use std::time::Duration;

/// 运行书签查看命令。
///
/// 返回 `Ok(true)` 表示参数已经被识别为线索命令，调用方应结束正常启动流程。
/// 返回 `Ok(false)` 表示这是普通日志工作台参数。
pub fn try_run(args: &[String]) -> Result<bool, String> {
    let Some(command) = args.first().map(String::as_str) else {
        return Ok(false);
    };
    if matches!(command, "follow" | "实时跟随") {
        run_follow(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "stacktraces" | "堆栈") {
        run_stacktraces(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "error-events" | "错误事件") {
        run_error_events(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "compare" | "diff" | "日志对比" | "比较") {
        run_compare(&args[1..])?;
        return Ok(true);
    }
    if command == "error-window-compare" {
        run_error_window_compare(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "time-window-context" | "时间窗口上下文") {
        run_time_window_context(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "error-log-compare" | "错误日志对比") {
        run_error_log_compare(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "request" | "请求") {
        run_request(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "trace" | "追踪" | "请求追踪") {
        run_trace(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "json-filter" | "JSON筛选") {
        run_json_filter(&args[1..])?;
        return Ok(true);
    }
    if command == "timeline" {
        if is_markdown_request_timeline_invocation(&args[1..]) {
            run_markdown_request_timeline(&args[1..])?;
        } else {
            run_request_trail(&args[1..])?;
        }
        return Ok(true);
    }
    if matches!(
        command,
        "request-trail" | "trail" | "请求轨迹" | "request-timeline" | "请求时间线"
    ) {
        run_request_trail(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "context" | "上下文") {
        run_context(&args[1..])?;
        return Ok(true);
    }
    if matches!(
        command,
        "error-context" | "错误上下文" | "error-context-export" | "错误上下文导出"
    ) {
        run_error_context(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "diagnostic-export" | "导出诊断") {
        run_diagnostic_export(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "error-clusters" | "错误归并") {
        run_error_summary(&args[1..], ErrorSummaryCommand::Clusters)?;
        return Ok(true);
    }
    if matches!(command, "error-summary" | "errors" | "错误摘要") {
        run_error_summary(&args[1..], ErrorSummaryCommand::Summary)?;
        return Ok(true);
    }
    if matches!(
        command,
        "error-message-rank" | "错误消息排行" | "error-message-ranking" | "错误消息排名"
    ) {
        run_error_message_ranking(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "error-timeline" | "错误时间线") {
        run_error_timeline(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "error-trend" | "错误趋势") {
        run_error_trend(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "time-bucket-summary" | "时间区间汇总") {
        run_time_bucket_summary(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "peaks" | "错误高峰") {
        run_error_peaks(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "event-timeline" | "事件时间线") {
        run_event_timeline(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "incident-brief" | "事件摘要") {
        run_incident_brief(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "field-stats" | "字段统计") {
        run_field_stats(&args[1..])?;
        return Ok(true);
    }
    if command == "smoke-error-groups" {
        run_smoke_error_groups(&args[1..])?;
        return Ok(true);
    }
    if matches!(
        command,
        "export" | "log-export" | "filtered-log-export" | "日志导出"
    ) {
        run_filtered_log_export(&args[1..])?;
        return Ok(true);
    }
    if matches!(command, "saved-searches" | "saved-search" | "常用搜索") {
        run_saved_searches(&args[1..])?;
        return Ok(true);
    }
    if !matches!(
        command,
        "bookmarks" | "bookmark" | "clues" | "clue" | "线索"
    ) {
        return Ok(false);
    }

    let options = parse_options(&args[1..])?;
    if options.help {
        print_help();
        return Ok(true);
    }

    let path = options.store_path.unwrap_or_else(|| {
        std::env::var_os("LOGLOOM_BOOKMARKS")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(logloom::log_bookmarks::DEFAULT_BOOKMARKS_FILE))
    });
    let store = BookmarkStore::open(&path)
        .map_err(|error| format!("读取书签文件 {} 失败：{error}", path.display()))?;
    if let Some(output_path) = options.output.as_deref() {
        validate_bookmark_export_path(output_path, &path, store.all())?;
    }

    let filter = BookmarkFilter {
        source: options.source,
        level: options.level,
        query: options.query.unwrap_or_default(),
    };
    let mut bookmarks = store.query(&filter);
    if let Some(id) = options.id.as_deref() {
        bookmarks.retain(|bookmark| bookmark.id == id);
    }

    if let Some(output_path) = options.output {
        let output = render_bookmark_json(&bookmarks)?;
        std::fs::write(&output_path, output)
            .map_err(|error| format!("写入书签导出文件 {} 失败：{error}", output_path.display()))?;
        println!(
            "书签已导出（{} 条）：{}",
            bookmarks.len(),
            output_path.display()
        );
        return Ok(true);
    }

    if options.json {
        println!("{}", render_bookmark_json(&bookmarks)?);
        return Ok(true);
    }

    print_text(&bookmarks, path.as_path());
    Ok(true)
}

#[derive(Debug, Default)]
struct FollowOptions {
    paths: Vec<PathBuf>,
    query: String,
    level: Option<String>,
    color: FollowColorMode,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FollowColorMode {
    #[default]
    Auto,
    Always,
    Never,
}

impl FollowColorMode {
    fn enabled(self, is_terminal: bool, no_color: bool) -> bool {
        match self {
            Self::Auto => is_terminal && !no_color,
            Self::Always => true,
            Self::Never => false,
        }
    }
}

fn parse_follow_options(args: &[String]) -> Result<FollowOptions, String> {
    let mut options = FollowOptions::default();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--file" | "--文件" => {
                index += 1;
                let path = args
                    .get(index)
                    .ok_or_else(|| "选项 --file 需要一个日志文件路径".to_string())?;
                if path.starts_with('-') {
                    return Err("选项 --file 需要一个日志文件路径".to_string());
                }
                if path.trim().is_empty() {
                    return Err("选项 --file 需要非空日志文件路径".to_string());
                }
                options.paths.push(PathBuf::from(path));
            }
            "-q" | "--query" | "--关键词" => {
                index += 1;
                let query = args
                    .get(index)
                    .ok_or_else(|| "选项 --query 需要一个关键词".to_string())?
                    .clone();
                if query.starts_with('-') {
                    return Err("选项 --query 需要一个关键词".to_string());
                }
                options.query = query;
                if options.query.trim().is_empty() {
                    return Err("选项 --query 需要非空关键词".to_string());
                }
            }
            "--level" | "--级别" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "选项 --level 需要一个级别".to_string())?;
                if value.starts_with('-') {
                    return Err("选项 --level 需要一个级别".to_string());
                }
                if value.trim().is_empty() {
                    return Err("选项 --level 需要非空级别".to_string());
                }
                options.level = Some(value.clone());
            }
            "--color" | "--颜色" => {
                index += 1;
                let value = args
                    .get(index)
                    .filter(|value| !value.starts_with('-'))
                    .ok_or_else(|| {
                        "选项 --color 需要一个颜色模式（auto、always 或 never）".to_string()
                    })?;
                options.color = match value.as_str() {
                    "auto" => FollowColorMode::Auto,
                    "always" => FollowColorMode::Always,
                    "never" => FollowColorMode::Never,
                    _ => {
                        return Err(format!(
                            "选项 --color 的值 {value:?} 无效，请使用 auto、always 或 never"
                        ));
                    }
                };
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知实时跟随选项：{value}\n运行 `logloom follow --help` 查看用法"
                ));
            }
            value => options.paths.push(PathBuf::from(value)),
        }
        index += 1;
    }

    Ok(options)
}

fn run_follow(args: &[String]) -> Result<(), String> {
    if args
        .iter()
        .any(|argument| matches!(argument.as_str(), "-h" | "--help"))
    {
        print_follow_help();
        return Ok(());
    }
    let options = parse_follow_options(args)?;
    if options.paths.is_empty() {
        return Err(
            "实时跟随至少需要一个日志文件；运行 `logloom follow --help` 查看用法".to_string(),
        );
    }

    let mut seen = std::collections::HashSet::new();
    let mut tails = Vec::new();
    for path in options.paths {
        let canonical_path = fs::canonicalize(&path)
            .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
        if !seen.insert(canonical_path) {
            continue;
        }
        let metadata = fs::metadata(&path)
            .map_err(|error| format!("读取日志文件 {} 元数据失败：{error}", path.display()))?;
        if !metadata.is_file() {
            return Err(format!("实时跟随路径 {} 不是普通文件", path.display()));
        }
        let file = File::open(&path)
            .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
        let snapshot_length = file
            .metadata()
            .map_err(|error| format!("读取日志文件 {} 元数据失败：{error}", path.display()))?
            .len();
        let mut snapshot = BufReader::new(file.take(snapshot_length));
        let mut line_number = 0;
        let mut snapshot_offset = 0;
        let mut scanned_bytes = 0;
        loop {
            let available = snapshot
                .fill_buf()
                .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
            if available.is_empty() {
                break;
            }
            if let Some(last_newline) = available.iter().rposition(|byte| *byte == b'\n') {
                line_number += available[..=last_newline]
                    .iter()
                    .filter(|byte| **byte == b'\n')
                    .count();
                snapshot_offset = scanned_bytes + last_newline as u64 + 1;
            }
            let consumed = available.len();
            scanned_bytes += consumed as u64;
            snapshot.consume(consumed);
        }
        tails.push(LiveTail::new(
            path.clone(),
            path.display().to_string(),
            snapshot_offset,
            line_number,
        ));
    }

    let running = Arc::new(AtomicBool::new(true));
    let signal_running = Arc::clone(&running);
    ctrlc::set_handler(move || signal_running.store(false, Ordering::SeqCst))
        .map_err(|error| format!("无法注册 Ctrl-C 停止处理：{error}"))?;

    let color = options.color.enabled(
        std::io::stdout().is_terminal(),
        std::env::var_os("NO_COLOR").is_some(),
    );
    let filter = SearchFilter {
        query: options.query,
        level: options.level,
        ..SearchFilter::default()
    };
    let startup_records = tails
        .iter_mut()
        .flat_map(|tail| tail.poll_filtered(&filter).records)
        .collect::<Vec<_>>();
    if startup_records.is_empty() {
        println!(
            "实时跟随已启动；暂无匹配的新日志，继续等待。按 Ctrl-C 停止。来源与行号会保留。\n"
        );
    } else {
        println!(
            "实时跟随已启动（按 Ctrl-C 停止）；只显示新增且匹配的完整行。来源与行号会保留。\n"
        );
    }
    std::io::stdout()
        .flush()
        .map_err(|error| format!("刷新输出失败：{error}"))?;
    for record in startup_records {
        println!("{}", render_tail_record(&record, color));
        std::io::stdout()
            .flush()
            .map_err(|error| format!("刷新输出失败：{error}"))?;
    }
    while running.load(Ordering::SeqCst) {
        for tail in &mut tails {
            for record in tail.poll_filtered(&filter).records {
                println!("{}", render_tail_record(&record, color));
                std::io::stdout()
                    .flush()
                    .map_err(|error| format!("刷新输出失败：{error}"))?;
            }
        }
        thread::sleep(Duration::from_millis(200));
    }
    println!("\n实时跟随已停止。日志文件未被修改。\n");
    Ok(())
}

fn print_follow_help() {
    println!(
        "logloom follow — 实时跟随新增日志\n\n用法：\n  logloom follow <日志文件...> [--file <日志文件>] [-q|--query <关键词>] [--level <级别>] [--color auto|always|never]\n  logloom 实时跟随 <日志文件...> [--文件 <日志文件>] [--关键词 <词>] [--级别 <级别>] [--颜色 auto|always|never]\n\n选项：\n  --file <日志文件>     指定要跟随的日志文件，可重复使用（兼容 --文件）\n  -q, --query <关键词>  仅显示包含关键词的新日志行（兼容 --关键词）\n  --level <级别>        仅显示指定级别的新日志行（兼容 --级别）\n  --color <模式>        输出颜色模式 auto、always 或 never，默认 auto（兼容 --颜色）\n  -h, --help            显示此帮助\n\n命令启动后只检查文件末尾新增的完整行，筛选条件可组合使用。输出保留文件路径、原始行号和原始内容；按 Ctrl-C 优雅停止，不会修改日志文件。\n颜色模式 auto 在终端按级别高亮；设置 NO_COLOR 或重定向输出时使用纯文本。always 强制着色，never 使用纯文本。\n\n示例：\n  logloom follow --file ./app.log --query timeout --level ERROR\n  logloom follow ./app.log --file ./worker.log -q 数据库\n  logloom 实时跟随 ./app.log --文件 ./worker.log --级别 WARN\n  logloom follow ./app.log --color always"
    );
}

fn run_stacktraces(args: &[String]) -> Result<(), String> {
    let mut files = Vec::new();
    let mut summary_filter = None;
    let mut json_output = false;
    let mut help = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => help = true,
            "--json" => json_output = true,
            "--summary" | "--摘要" => {
                index += 1;
                summary_filter = Some(
                    args.get(index)
                        .ok_or_else(|| "选项 --summary 需要一个异常摘要".to_string())?
                        .clone(),
                );
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知堆栈选项：{value}\n运行 `logloom stacktraces --help` 查看用法"
                ));
            }
            value => files.push(value.to_string()),
        }
        index += 1;
    }
    if help {
        print_stacktraces_help();
        return Ok(());
    }
    if files.is_empty() {
        return Err(
            "堆栈命令至少需要一个日志文件；运行 `logloom stacktraces --help` 查看用法".to_string(),
        );
    }

    let mut store = LogStore::new();
    for path in files {
        store
            .load_path(std::path::Path::new(&path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }
    let events = events_from_store(&store);
    let filtered = events
        .iter()
        .filter(|event| {
            summary_filter
                .as_deref()
                .is_none_or(|summary| event.summary == summary)
        })
        .collect::<Vec<_>>();
    let mut counts = HashMap::<String, usize>::new();
    for event in &filtered {
        *counts.entry(event.summary.clone()).or_default() += 1;
    }

    if json_output {
        let mut summaries = counts
            .into_iter()
            .map(|(summary, count)| {
                let error_type = filtered
                    .iter()
                    .find(|event| event.summary == summary)
                    .map(|event| event.error_type.as_str())
                    .unwrap_or_default();
                json!({"summary": summary, "error_type": error_type, "count": count})
            })
            .collect::<Vec<_>>();
        summaries.sort_by(|left, right| {
            right["count"]
                .as_u64()
                .cmp(&left["count"].as_u64())
                .then_with(|| left["summary"].as_str().cmp(&right["summary"].as_str()))
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "total": filtered.len(),
                "summaries": summaries,
                "events": filtered,
            }))
            .map_err(|error| format!("序列化堆栈事件失败：{error}"))?
        );
    } else {
        print_stacktraces(&filtered, &counts);
    }
    Ok(())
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

fn print_stacktraces(events: &[&MultilineEvent], counts: &HashMap<String, usize>) {
    println!("堆栈事件：{} 次，{} 种异常摘要", events.len(), counts.len());
    for event in events {
        println!(
            "\n{}（{} 次） — {}:{}-{}",
            event.summary,
            counts.get(&event.summary).copied().unwrap_or(0),
            event.source,
            event.start_line,
            event.end_line
        );
        println!("{}", event.raw);
    }
}

fn print_stacktraces_help() {
    println!(
        "logloom stacktraces — 按异常摘要查看完整堆栈事件\n\n用法：\n  logloom stacktraces <日志文件...> [--summary <摘要>] [--json]\n  logloom 堆栈 <日志文件...> [--摘要 <摘要>] [--json]\n\n识别 Python Traceback 与常见 Java 异常，保留原始行号和完整文本。结果按异常摘要统计次数，并列出每次发生的位置；--summary 可精确筛选摘要，--json 输出机器可读结果。\n\n示例：\n  logloom stacktraces ./app.log ./worker.log\n  logloom stacktraces ./app.log --summary 'ValueError: invalid input'\n  logloom stacktraces ./app.log --json"
    );
}

#[derive(Debug, Default)]
struct ErrorEventsOptions {
    files: Vec<String>,
    query: Option<String>,
    level: Option<String>,
    from: Option<String>,
    to: Option<String>,
    json: bool,
    help: bool,
}

#[derive(Debug, Serialize)]
struct ErrorEvent {
    kind: &'static str,
    source: String,
    start_line: usize,
    end_line: usize,
    timestamp: Option<String>,
    level: String,
    summary: String,
    raw: String,
}

fn run_error_events(args: &[String]) -> Result<(), String> {
    let options = parse_error_events_options(args)?;
    if options.help {
        print_error_events_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "错误事件命令至少需要一个日志文件；运行 `logloom error-events --help` 查看用法"
                .to_string(),
        );
    }

    let mut store = LogStore::new();
    for path in &options.files {
        if path == "-" {
            store
                .load_reader(BufReader::new(std::io::stdin()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
        } else {
            store
                .load_path(Path::new(path))
                .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
        }
    }

    let events = error_events_from_store(&store, &options);
    if options.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({"total": events.len(), "events": events}))
                .map_err(|error| format!("序列化错误事件失败：{error}"))?
        );
    } else if events.is_empty() {
        println!("没有找到符合条件的错误事件。");
    } else {
        println!("错误事件（{} 条）：", events.len());
        for event in &events {
            let line_range = if event.start_line == event.end_line {
                event.start_line.to_string()
            } else {
                format!("{}-{}", event.start_line, event.end_line)
            };
            println!(
                "\n{}:{} [{}] {}",
                event.source, line_range, event.level, event.summary
            );
            println!("{}", event.raw);
        }
    }
    Ok(())
}

fn error_events_from_store(store: &LogStore, options: &ErrorEventsOptions) -> Vec<ErrorEvent> {
    let mut source_order = HashMap::<&str, usize>::new();
    for entry in &store.entries {
        let next_order = source_order.len();
        source_order
            .entry(entry.source.as_str())
            .or_insert(next_order);
    }

    let stack_events = events_from_store(store);
    let mut covered_lines = stack_events
        .iter()
        .flat_map(|event| {
            event
                .lines
                .iter()
                .map(move |line| (event.source.clone(), line.line_number))
        })
        .collect::<HashSet<_>>();
    let mut ordered_events = Vec::<(usize, usize, ErrorEvent)>::new();
    for event in stack_events {
        let adjacent_header = store.entries.iter().find(|entry| {
            entry.source == event.source
                && entry.line_number.checked_add(1) == Some(event.start_line)
                && entry.level.as_deref().is_some_and(is_error_level)
                && !covered_lines.contains(&(entry.source.clone(), entry.line_number))
        });
        let event_entries = store.entries.iter().filter(|entry| {
            entry.source == event.source
                && (event.start_line..=event.end_line).contains(&entry.line_number)
        });
        let timestamp = adjacent_header
            .and_then(|entry| entry.timestamp.clone())
            .or_else(|| {
                event_entries
                    .clone()
                    .find_map(|entry| entry.timestamp.clone())
            });
        let level = adjacent_header
            .and_then(|entry| entry.level.clone())
            .or_else(|| {
                event_entries
                    .filter_map(|entry| entry.level.as_deref())
                    .find(|level| is_error_level(level))
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "ERROR".to_string());
        let start_line = adjacent_header
            .map(|entry| entry.line_number)
            .unwrap_or(event.start_line);
        let raw = adjacent_header
            .map(|entry| format!("{}\n{}", entry.raw, event.raw))
            .unwrap_or(event.raw);
        let error_event = ErrorEvent {
            kind: "stacktrace",
            source: event.source.clone(),
            start_line,
            end_line: event.end_line,
            timestamp,
            level,
            summary: event.summary,
            raw,
        };
        if let Some(header) = adjacent_header {
            covered_lines.insert((header.source.clone(), header.line_number));
        }
        if error_event_matches(&error_event, options) {
            ordered_events.push((
                source_order
                    .get(error_event.source.as_str())
                    .copied()
                    .unwrap_or(usize::MAX),
                error_event.start_line,
                error_event,
            ));
        }
    }

    for entry in &store.entries {
        if covered_lines.contains(&(entry.source.clone(), entry.line_number))
            || !entry.level.as_deref().is_some_and(is_error_level)
        {
            continue;
        }
        let error_event = ErrorEvent {
            kind: "log",
            source: entry.source.clone(),
            start_line: entry.line_number,
            end_line: entry.line_number,
            timestamp: entry.timestamp.clone(),
            level: entry.level.clone().unwrap_or_default(),
            summary: entry.message.clone(),
            raw: entry.raw.clone(),
        };
        if error_event_matches(&error_event, options) {
            ordered_events.push((
                source_order
                    .get(error_event.source.as_str())
                    .copied()
                    .unwrap_or(usize::MAX),
                error_event.start_line,
                error_event,
            ));
        }
    }

    ordered_events.sort_by_key(|(source_index, line_number, _)| (*source_index, *line_number));
    ordered_events
        .into_iter()
        .map(|(_, _, event)| event)
        .collect()
}

fn error_event_matches(event: &ErrorEvent, options: &ErrorEventsOptions) -> bool {
    if options
        .level
        .as_deref()
        .is_some_and(|level| !event.level.eq_ignore_ascii_case(level))
    {
        return false;
    }
    if let Some(query) = options.query.as_deref() {
        let searchable = format!("{} {}", event.raw, event.summary).to_lowercase();
        if !query
            .split_whitespace()
            .map(str::to_lowercase)
            .all(|term| searchable.contains(&term))
        {
            return false;
        }
    }
    if let Some(from) = options.from.as_deref() {
        if event
            .timestamp
            .as_deref()
            .is_none_or(|timestamp| !logloom::time_navigation::at_or_after(timestamp, from))
        {
            return false;
        }
    }
    if let Some(to) = options.to.as_deref() {
        if event
            .timestamp
            .as_deref()
            .is_none_or(|timestamp| !logloom::time_navigation::at_or_before(timestamp, to))
        {
            return false;
        }
    }
    true
}

fn is_error_level(level: &str) -> bool {
    ["ERROR", "FATAL", "CRITICAL"]
        .iter()
        .any(|error_level| level.eq_ignore_ascii_case(error_level))
}

fn parse_error_events_options(args: &[String]) -> Result<ErrorEventsOptions, String> {
    let mut options = ErrorEventsOptions::default();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--json" => options.json = true,
            "--query" | "--关键词" | "-q" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空关键词"));
                }
                options.query = Some(value);
            }
            "--level" | "--级别" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(value);
            }
            "--from" | "--to" | "--起始时间" | "--结束时间" => {
                let value = next_value(args, &mut index, argument)?;
                if logloom::time_navigation::parse_timestamp(&value).is_none() {
                    return Err(format!(
                        "{argument} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
                    ));
                }
                if matches!(argument, "--from" | "--起始时间") {
                    options.from = Some(value);
                } else {
                    options.to = Some(value);
                }
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知错误事件选项：{value}\n运行 `logloom error-events --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    Ok(options)
}

fn print_error_events_help() {
    println!(
        "logloom error-events — 查看异常堆栈和单行错误事件\n\n用法：\n  logloom error-events <日志文件...> [选项]\n  logloom 错误事件 <日志文件...> [选项]\n\n选项：\n  -q, --query, --关键词 <文本>  按事件原文筛选（所有词均需匹配）\n  --level, --级别 <级别>        按 ERROR、FATAL 或 CRITICAL 级别筛选\n  --from, --起始时间 <时间>     包含此时间及之后的事件\n  --to, --结束时间 <时间>       包含此时间及之前的事件\n  --json                        输出 JSON\n  -h, --help                    显示此帮助\n\n支持用 - 从标准输入读取。Python Traceback 和 Java 异常堆栈以完整事件显示，不会重复列出其中的日志行。紧邻堆栈前的 ERROR、FATAL 或 CRITICAL 标题会并入同一事件。时间支持 YYYY-MM-DD、ISO 时间和 Unix 时间戳。\n\n示例：\n  logloom error-events ./app.log --query database --level ERROR\n  logloom 错误事件 ./app.log --关键词 数据库 --起始时间 2026-12-17\n  cat ./app.log | logloom error-events - --json"
    );
}

fn run_compare(args: &[String]) -> Result<(), String> {
    let mut paths = Vec::new();
    let mut json = false;
    let mut normalize = true;
    let mut level = None;
    let mut help = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => help = true,
            "--json" => json = true,
            "--no-normalize" => normalize = false,
            "--level" | "--级别" => {
                let option = args[index].clone();
                let value = next_value(args, &mut index, &option)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {option} 需要非空级别"));
                }
                level = Some(value.trim().to_string());
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知日志对比选项：{value}\n运行 `logloom compare --help` 查看用法"
                ));
            }
            value => paths.push(value.to_string()),
        }
        index += 1;
    }
    if help {
        print_compare_help();
        return Ok(());
    }
    if paths.len() != 2 {
        return Err(
            "日志对比需要恰好两个日志文件（部署前、部署后）；运行 `logloom compare --help` 查看用法"
                .to_string(),
        );
    }

    let mut result = compare_files_with_normalization(&paths[0], &paths[1], normalize)
        .map_err(|error| format!("读取日志文件失败：{error}"))?;
    if let Some(level) = level.as_deref() {
        filter_comparison_level(&mut result, level);
    }
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&result)
                .map_err(|error| format!("序列化日志对比结果失败：{error}"))?
        );
    } else if let Some(level) = level.as_deref() {
        print_compare_level_result(&result, level);
    } else {
        print_compare_result(&result);
    }
    Ok(())
}

fn filter_comparison_level(result: &mut RunComparison, level: &str) {
    result.groups.retain(|group| {
        group
            .level
            .as_deref()
            .is_some_and(|group_level| group_level.eq_ignore_ascii_case(level.trim()))
    });
    result.counts = ChangeCounts::default();
    for group in &result.groups {
        match group.kind {
            ChangeKind::Added => result.counts.added += 1,
            ChangeKind::Removed => result.counts.removed += 1,
            ChangeKind::Increased => result.counts.increased += 1,
            ChangeKind::Decreased => result.counts.decreased += 1,
            ChangeKind::Unchanged => result.counts.unchanged += 1,
        }
    }
}

fn print_compare_level_result(result: &RunComparison, level: &str) {
    let level = level.to_uppercase();
    let group_label = if level == "ERROR" {
        "错误组"
    } else {
        "消息组"
    };
    let persistent = result.counts.increased + result.counts.decreased + result.counts.unchanged;
    println!(
        "日志级别对比：{}；{}（左侧） ↔ {}（右侧）",
        level, result.left_source, result.right_source
    );
    println!(
        "{group_label}变化：新增 {}，消失 {}，持续 {}（次数增多 {}，次数减少 {}，未变化 {}）",
        result.counts.added,
        result.counts.removed,
        persistent,
        result.counts.increased,
        result.counts.decreased,
        result.counts.unchanged
    );

    let added = result
        .groups
        .iter()
        .filter(|group| group.kind == ChangeKind::Added)
        .collect::<Vec<_>>();
    let removed = result
        .groups
        .iter()
        .filter(|group| group.kind == ChangeKind::Removed)
        .collect::<Vec<_>>();
    let persistent_groups = result
        .groups
        .iter()
        .filter(|group| {
            matches!(
                group.kind,
                ChangeKind::Increased | ChangeKind::Decreased | ChangeKind::Unchanged
            )
        })
        .collect::<Vec<_>>();
    print_compare_groups(&format!("新增{group_label}"), &added);
    print_compare_groups(&format!("消失{group_label}"), &removed);
    print_compare_groups(&format!("持续{group_label}"), &persistent_groups);
}

fn print_compare_result(result: &RunComparison) {
    println!(
        "日志对比：{}（左侧） ↔ {}（右侧）",
        result.left_source, result.right_source
    );
    println!(
        "消息组统计：新增 {}，消失 {}，次数增多 {}，次数减少 {}，未变化 {}",
        result.counts.added,
        result.counts.removed,
        result.counts.increased,
        result.counts.decreased,
        result.counts.unchanged
    );
    print_compare_section("新增（仅右侧）", &result.groups, ChangeKind::Added);
    print_compare_section("消失（仅左侧）", &result.groups, ChangeKind::Removed);
    print_compare_section("次数增多", &result.groups, ChangeKind::Increased);
    print_compare_section("次数减少", &result.groups, ChangeKind::Decreased);
}

fn print_compare_section(title: &str, groups: &[RunComparisonGroup], kind: ChangeKind) {
    let matching_groups = groups
        .iter()
        .filter(|group| group.kind == kind)
        .collect::<Vec<_>>();
    print_compare_groups(title, &matching_groups);
}

fn print_compare_groups(title: &str, matching_groups: &[&RunComparisonGroup]) {
    println!("\n{title}（{} 个消息组）", matching_groups.len());
    if matching_groups.is_empty() {
        println!("  无");
        return;
    }
    for group in matching_groups {
        println!(
            "  [{}] {}（左侧 {} 次 → 右侧 {} 次）",
            group.level.as_deref().unwrap_or("未知级别"),
            group.message,
            group.left_count,
            group.right_count
        );
        for entry in &group.left_entries {
            println!(
                "    左侧 {}:{} | {}",
                entry.source, entry.line_number, entry.raw
            );
        }
        for entry in &group.right_entries {
            println!(
                "    右侧 {}:{} | {}",
                entry.source, entry.line_number, entry.raw
            );
        }
    }
}

fn print_compare_help() {
    println!(
        "logloom compare — 按级别和消息归组比较两次运行\n\n用法：\n  logloom compare <左侧日志> <右侧日志> [--level <级别>] [--no-normalize] [--json]\n  logloom diff <左侧日志> <右侧日志> [--level <级别>] [--no-normalize] [--json]\n\n说明：\n  左侧作为基线，右侧作为新运行。归组时会折叠多余空白并忽略大小写。默认还会归一化常见日期时间以及 request_id、trace_id、correlation_id 等编号值，这些规则只用于归组，展示内容仍保留原文。结果按日志级别和消息统计新增、消失、次数增多或减少的组，并列出两侧原始文件、行号和日志行。使用 --level 只显示指定级别；错误级别摘要会将两侧均出现的组汇总为持续错误组。\n  --level, --级别 <级别>  仅比较指定日志级别（不区分大小写）\n  --no-normalize         关闭时间戳和常见编号值的动态归一化\n  --json                 输出含统计、原文和位置的 JSON 结果\n  -h, --help             显示此帮助\n\n示例：\n  logloom compare ./release-before.log ./release-after.log\n  logloom compare ./before.log ./after.log --level error\n  logloom compare ./before.log ./after.log --no-normalize --json\n  logloom 日志对比 before.log after.log --级别 ERROR"
    );
}

fn run_error_window_compare(args: &[String]) -> Result<(), String> {
    let mut files = Vec::new();
    let mut before_from = None;
    let mut before_to = None;
    let mut after_from = None;
    let mut after_to = None;
    let mut key_field = None;
    let mut json_output = false;
    let mut markdown_output = None;
    let mut help = false;
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => help = true,
            "--json" => json_output = true,
            "--markdown" => {
                markdown_output = Some(PathBuf::from(next_error_window_compare_value(
                    args,
                    &mut index,
                    "--markdown",
                )?));
            }
            "--group-by" => {
                let value = next_error_window_compare_value(args, &mut index, "--group-by")?;
                key_field = if value.trim().eq_ignore_ascii_case("message") {
                    None
                } else {
                    Some(value.trim().to_string())
                };
            }
            "--before-from" => {
                before_from = Some(next_option_value(args, &mut index, "--before-from")?)
            }
            "--before-to" => before_to = Some(next_option_value(args, &mut index, "--before-to")?),
            "--after-from" => {
                after_from = Some(next_option_value(args, &mut index, "--after-from")?)
            }
            "--after-to" => after_to = Some(next_option_value(args, &mut index, "--after-to")?),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知错误窗口对比选项：{value}\n运行 `logloom error-window-compare --help` 查看用法"
                ));
            }
            value => files.push(value.to_string()),
        }
        index += 1;
    }

    if help {
        print_error_window_compare_help();
        return Ok(());
    }
    if json_output && markdown_output.is_some() {
        return Err("--json 与 --markdown 不能同时使用".to_string());
    }
    if files.is_empty() {
        return Err(
            "错误窗口对比至少需要一个日志文件；运行 `logloom error-window-compare --help` 查看用法"
                .to_string(),
        );
    }

    let before_window = logloom::log_comparison::ComparisonWindow {
        from: before_from.ok_or_else(|| "缺少必需选项 --before-from".to_string())?,
        to: before_to.ok_or_else(|| "缺少必需选项 --before-to".to_string())?,
    };
    let after_window = logloom::log_comparison::ComparisonWindow {
        from: after_from.ok_or_else(|| "缺少必需选项 --after-from".to_string())?,
        to: after_to.ok_or_else(|| "缺少必需选项 --after-to".to_string())?,
    };
    let options = logloom::log_comparison::ErrorWindowComparisonOptions { key_field };
    logloom::log_comparison::compare_error_windows_with_options(
        &[],
        None,
        &before_window,
        &after_window,
        &options,
    )
    .map_err(|error| format!("错误窗口无效：{error}"))?;
    let mut store = LogStore::new();
    for path in &files {
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }
    let comparison = logloom::log_comparison::compare_error_windows_with_options(
        &store.entries,
        None,
        &before_window,
        &after_window,
        &options,
    )
    .map_err(|error| format!("错误窗口无效：{error}"))?;

    let report = if json_output {
        serde_json::to_string_pretty(&comparison)
            .map_err(|error| format!("序列化错误窗口对比结果失败：{error}"))?
            + "\n"
    } else if markdown_output.is_some() {
        render_error_window_comparison_markdown(&comparison)
    } else {
        render_error_window_comparison(&comparison)
    };
    if let Some(path) = markdown_output {
        if files.iter().any(|input| same_path(&path, Path::new(input)))
            || store
                .entries
                .iter()
                .any(|entry| same_path(&path, Path::new(&entry.source)))
        {
            return Err(format!(
                "Markdown 报告不能覆盖输入日志文件：{}",
                path.display()
            ));
        }
        fs::write(&path, report)
            .map_err(|error| format!("写入 Markdown 报告 {} 失败：{error}", path.display()))?;
        println!("Markdown 报告已写入：{}", path.display());
    } else {
        print!("{report}");
    }
    Ok(())
}

fn next_error_window_compare_value(
    args: &[String],
    index: &mut usize,
    option: &str,
) -> Result<String, String> {
    let value = next_value(args, index, option)?;
    if value.trim().is_empty() || value.starts_with('-') {
        return Err(format!(
            "选项 {option} 需要一个非空值，不能使用其他选项代替"
        ));
    }
    Ok(value)
}

fn render_error_window_comparison(
    comparison: &logloom::log_comparison::ErrorWindowComparison,
) -> String {
    let mut report = String::new();
    let _ = writeln!(
        report,
        "错误窗口对比：{} 至 {} ↔ {} 至 {}",
        comparison.left_window.from,
        comparison.left_window.to,
        comparison.right_window.from,
        comparison.right_window.to
    );
    let _ = writeln!(
        report,
        "分组字段：{}（均同时按级别区分）；窗口时长：之前 {:.6} 秒，之后 {:.6} 秒",
        comparison
            .key_field
            .as_deref()
            .unwrap_or("message（完整消息）"),
        comparison.left_duration_seconds,
        comparison.right_duration_seconds
    );
    let _ = writeln!(
        report,
        "错误日志总数：之前 {}，之后 {}；错误组新增 {}，消失 {}，增加 {}，减少 {}，未变化 {}",
        comparison.left_total_errors,
        comparison.right_total_errors,
        comparison.counts.added,
        comparison.counts.removed,
        comparison.counts.increased,
        comparison.counts.decreased,
        comparison.counts.unchanged
    );
    let _ = writeln!(
        report,
        "每分钟错误频率：之前 {}，之后 {}；缺少或无法解析时间戳的错误 {} 条（不纳入任一窗口）",
        format_error_window_rate(comparison.left_rate_per_minute),
        format_error_window_rate(comparison.right_rate_per_minute),
        comparison.untimed_error_count
    );
    report.push_str("变化类型按每分钟频率判定，不是流量归一化的错误率，也不证明因果；窗口经过时间必须大于零。\n");
    if comparison.rows.is_empty() {
        report.push_str("两个窗口均无符合条件的错误记录。\n");
    }

    for row in &comparison.rows {
        let _ = writeln!(
            report,
            "\n[{}] [{}] {}（之前 {} 次 → 之后 {} 次，次数差 {:+}）",
            error_window_change_label(row.kind),
            row.level,
            row.normalized_key,
            row.left_count,
            row.right_count,
            row.delta
        );
        let _ = writeln!(
            report,
            "  每分钟：{} → {}；频率差 {}；频率变化 {}",
            format_error_window_rate(row.left_rate_per_minute),
            format_error_window_rate(row.right_rate_per_minute),
            format_error_window_rate(row.rate_delta_per_minute),
            format_error_window_percent(row.rate_change_percent)
        );
        for (label, group) in [("之前", row.left.as_ref()), ("之后", row.right.as_ref())] {
            if let Some(group) = group {
                for entry in &group.entries {
                    let _ = writeln!(
                        report,
                        "  {label} {}:{} | {}",
                        entry.source, entry.line_number, entry.raw
                    );
                }
            }
        }
    }
    if !comparison.untimed_errors.is_empty() {
        report.push_str("\n未分配到窗口的错误：\n");
        for entry in &comparison.untimed_errors {
            let _ = writeln!(
                report,
                "  {}:{} | {}",
                entry.source, entry.line_number, entry.raw
            );
        }
    }
    report
}

fn format_error_window_rate(rate: Option<f64>) -> String {
    rate.map_or_else(|| "N/A".to_string(), |rate| format!("{rate:.6}"))
}

fn format_error_window_percent(percent: Option<f64>) -> String {
    percent.map_or_else(|| "N/A".to_string(), |percent| format!("{percent:+.2}%"))
}

fn error_window_markdown_escape(value: &str) -> String {
    markdown_escape(
        &value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;"),
    )
    .replace('`', "\\`")
    .replace('[', "\\[")
    .replace(']', "\\]")
    .replace('*', "\\*")
    .replace('_', "\\_")
}

fn render_error_window_comparison_markdown(
    comparison: &logloom::log_comparison::ErrorWindowComparison,
) -> String {
    let mut report = String::from("# 错误窗口对比\n\n");
    let _ = writeln!(
        report,
        "分组字段：{}（均同时按级别区分）。默认保留完整消息，字段缺失时回退到完整消息。\n",
        error_window_markdown_escape(comparison.key_field.as_deref().unwrap_or("message"))
    );
    report.push_str("| 窗口 | 起始（包含） | 结束（包含） | 时长（秒） | 错误次数 | 每分钟频率 |\n| --- | --- | --- | ---: | ---: | ---: |\n");
    for (label, window, duration, count, rate) in [
        (
            "之前",
            &comparison.left_window,
            comparison.left_duration_seconds,
            comparison.left_total_errors,
            comparison.left_rate_per_minute,
        ),
        (
            "之后",
            &comparison.right_window,
            comparison.right_duration_seconds,
            comparison.right_total_errors,
            comparison.right_rate_per_minute,
        ),
    ] {
        let _ = writeln!(
            report,
            "| {label} | {} | {} | {duration:.6} | {count} | {} |",
            error_window_markdown_escape(&window.from),
            error_window_markdown_escape(&window.to),
            format_error_window_rate(rate)
        );
    }
    let _ = writeln!(
        report,
        "\n错误组：新增 {}，消失 {}，增加 {}，减少 {}，未变化 {}。\n\n缺少或无法解析时间戳的错误：{} 条，不纳入任一窗口。\n",
        comparison.counts.added,
        comparison.counts.removed,
        comparison.counts.increased,
        comparison.counts.decreased,
        comparison.counts.unchanged,
        comparison.untimed_error_count
    );
    report.push_str("频率按各自窗口时长换算为每分钟次数，不是按请求流量归一化的错误率，也不证明因果。变化类型按频率判定，窗口经过时间必须大于零。之前频率为零时，频率变化百分比为 N/A。报告包含完整原文，分享前请检查并脱敏。\n\n## 错误组变化\n\n");
    if comparison.rows.is_empty() {
        report.push_str("两个窗口均无符合条件的错误记录。\n");
    } else {
        report.push_str("| 变化 | 级别 | 分组键 | 之前次数 | 之后次数 | 次数差 | 之前每分钟 | 之后每分钟 | 每分钟差 | 频率变化 |\n| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    }
    for row in &comparison.rows {
        let _ = writeln!(
            report,
            "| {} | {} | {} | {} | {} | {:+} | {} | {} | {} | {} |",
            error_window_change_label(row.kind),
            error_window_markdown_escape(&row.level),
            error_window_markdown_escape(&row.normalized_key),
            row.left_count,
            row.right_count,
            row.delta,
            format_error_window_rate(row.left_rate_per_minute),
            format_error_window_rate(row.right_rate_per_minute),
            format_error_window_rate(row.rate_delta_per_minute),
            format_error_window_percent(row.rate_change_percent)
        );
    }
    report.push_str("\n## 原始记录与来源\n");
    for row in &comparison.rows {
        let _ = writeln!(
            report,
            "\n### [{}] {}\n\n| 窗口 | 来源:行号 | 原始日志 |\n| --- | --- | --- |",
            error_window_markdown_escape(&row.level),
            error_window_markdown_escape(&row.normalized_key)
        );
        for (label, group) in [("之前", row.left.as_ref()), ("之后", row.right.as_ref())] {
            if let Some(group) = group {
                for entry in &group.entries {
                    let _ = writeln!(
                        report,
                        "| {label} | {}:{} | {} |",
                        error_window_markdown_escape(&entry.source),
                        entry.line_number,
                        error_window_markdown_escape(&entry.raw)
                    );
                }
            }
        }
    }
    if !comparison.untimed_errors.is_empty() {
        report.push_str("\n## 未分配到窗口的错误\n\n| 来源:行号 | 原始日志 |\n| --- | --- |\n");
        for entry in &comparison.untimed_errors {
            let _ = writeln!(
                report,
                "| {}:{} | {} |",
                error_window_markdown_escape(&entry.source),
                entry.line_number,
                error_window_markdown_escape(&entry.raw)
            );
        }
    }
    report
}

fn error_window_change_label(kind: logloom::log_comparison::ErrorWindowChangeKind) -> &'static str {
    use logloom::log_comparison::ErrorWindowChangeKind;
    match kind {
        ErrorWindowChangeKind::Added => "新增",
        ErrorWindowChangeKind::Removed => "消失",
        ErrorWindowChangeKind::Increased => "增加",
        ErrorWindowChangeKind::Decreased => "减少",
        ErrorWindowChangeKind::Unchanged => "未变化",
    }
}

fn print_error_window_compare_help() {
    println!(
        "logloom error-window-compare — 比较两个时间窗口内的错误次数和每分钟频率\n\n用法：\n  logloom error-window-compare <日志文件...> --before-from <时间> --before-to <时间> --after-from <时间> --after-to <时间> [--group-by message|字段] [--json | --markdown <路径>]\n\n参数：\n  --before-from <时间>  之前窗口的起始时间（包含）\n  --before-to <时间>    之前窗口的结束时间（包含）\n  --after-from <时间>   之后窗口的起始时间（包含）\n  --after-to <时间>     之后窗口的结束时间（包含）\n  --group-by <字段>     默认 message，按级别和完整消息精确分组，不归一化数字或 ID；也可指定 error_code、event_name 或任意字段（支持 error.code 等 JSON 路径），字段缺失或为空时回退到完整消息并以“完整消息：”标记\n  --json                将保留两侧错误组及原始日志行的 JSON 报告输出到终端\n  --markdown <路径>     将 Markdown 报告写入指定文件，与 --json 互斥；不能覆盖输入日志\n  -h, --help            显示此帮助\n\n说明：\n  仅比较 ERROR、FATAL、CRITICAL。频率按各自窗口的经过时间换算为每分钟次数，不是流量归一化的错误率；次数下降时频率仍可能增加。变化类型按频率判定，窗口经过时间必须大于零。之前频率为零时，频率变化百分比为 N/A。\n  缺少或无法解析时间戳的错误单独计数，不纳入任一窗口；窗口外记录也不计入两侧。JSON 和 Markdown 保留来源、行号和原始记录，分享前请检查并脱敏。\n\n示例：\n  logloom error-window-compare ./app.log --before-from 2026-12-10T00:00:00Z --before-to 2026-12-10T23:59:59Z --after-from 2026-12-11T00:00:00Z --after-to 2026-12-11T23:59:59Z --json\n  logloom error-window-compare ./api.jsonl ./worker.jsonl --before-from 2026-12-20T09:00:00Z --before-to 2026-12-20T09:10:00Z --after-from 2026-12-20T10:00:00Z --after-to 2026-12-20T10:05:00Z --group-by error_code --markdown ./comparison.md"
    );
}

#[derive(Debug)]
struct TimeWindowContextOptions {
    files: Vec<String>,
    from: Option<String>,
    to: Option<String>,
    before: usize,
    after: usize,
    output: Option<PathBuf>,
    help: bool,
}

fn run_time_window_context(args: &[String]) -> Result<(), String> {
    let options = parse_time_window_context_options(args)?;
    if options.help {
        print_time_window_context_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "时间窗口上下文至少需要一个日志文件；运行 `logloom time-window-context --help` 查看用法"
                .to_string(),
        );
    }

    let from = options
        .from
        .as_deref()
        .ok_or_else(|| "缺少必需选项 --from".to_string())?;
    let to = options
        .to
        .as_deref()
        .ok_or_else(|| "缺少必需选项 --to".to_string())?;
    let mut store = LogStore::new();
    for path in &options.files {
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let report = logloom::time_window_context::build_time_window_context(
        &store.entries,
        from,
        to,
        options.before,
        options.after,
    )
    .map_err(|error| format!("构建时间窗口上下文失败：{error}"))?;
    let markdown = logloom::time_window_context::render_time_window_context_markdown(&report);

    if let Some(output_path) = options.output {
        fs::write(&output_path, markdown).map_err(|error| {
            format!(
                "写入时间窗口上下文报告 {} 失败：{error}",
                output_path.display()
            )
        })?;
        println!("时间窗口上下文报告已写入：{}", output_path.display());
    } else {
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(markdown.as_bytes())
            .map_err(|error| format!("写入标准输出失败：{error}"))?;
    }
    Ok(())
}

fn parse_time_window_context_options(args: &[String]) -> Result<TimeWindowContextOptions, String> {
    let mut options = TimeWindowContextOptions {
        files: Vec::new(),
        from: None,
        to: None,
        before: 5,
        after: 5,
        output: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--from" => options.from = Some(next_value(args, &mut index, argument)?),
            "--to" => options.to = Some(next_value(args, &mut index, argument)?),
            "--before" => {
                options.before =
                    parse_context_count(&next_value(args, &mut index, argument)?, argument)?;
            }
            "--after" => {
                options.after =
                    parse_context_count(&next_value(args, &mut index, argument)?, argument)?;
            }
            "--output" => {
                if options.output.is_some() {
                    return Err("选项 --output 只能指定一次".to_string());
                }
                options.output = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知时间窗口上下文选项：{value}\n运行 `logloom time-window-context --help` 查看用法"
                ));
            }
            path => options.files.push(path.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    if options
        .output
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err("--output 需要非空文件路径".to_string());
    }
    Ok(options)
}

fn print_time_window_context_help() {
    println!(
        "logloom time-window-context — 汇总时间范围内的日志及前后上下文\n\n用法：\n  logloom time-window-context <日志文件...> --from <时间> --to <时间> [选项]\n  logloom 时间窗口上下文 <日志文件...> --from <时间> --to <时间> [选项]\n\n选项：\n  --from <时间>       时间范围起点（必需，包含）\n  --to <时间>         时间范围终点（必需，包含）\n  --before <数量>     范围前显示的上下文行数，默认 5\n  --after <数量>      范围后显示的上下文行数，默认 5\n  --output <路径>     将 Markdown 报告写入文件；省略时输出到标准输出\n  -h, --help          显示此帮助\n\n时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。\n\n示例：\n  logloom time-window-context ./app.log ./worker.log --from 2026-12-10T08:00:00Z --to 2026-12-10T09:00:00Z --before 5 --after 3\n  logloom 时间窗口上下文 ./app.log --from 2026-12-10 --to 2026-12-11 --output ./window.md"
    );
}

fn run_error_log_compare(args: &[String]) -> Result<(), String> {
    let mut files = Vec::new();
    let mut json_output = false;
    let mut output = None;
    let mut help = false;
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => help = true,
            "--json" => json_output = true,
            "--output" | "-o" => {
                if output.is_some() {
                    return Err("选项 --output 只能指定一次".to_string());
                }
                output = Some(PathBuf::from(next_value(args, &mut index, "--output")?));
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知错误日志对比选项：{value}\n运行 `logloom error-log-compare --help` 查看用法"
                ));
            }
            value => files.push(value.to_string()),
        }
        index += 1;
    }

    if help {
        print_error_log_compare_help();
        return Ok(());
    }
    if files.len() != 2 {
        return Err(
            "错误日志对比需要恰好两份日志：发布前文件和发布后文件；运行 `logloom error-log-compare --help` 查看用法"
                .to_string(),
        );
    }
    if json_output && output.is_some() {
        return Err("--json 与 --output 不能同时使用".to_string());
    }
    if let Some(path) = output.as_deref() {
        validate_error_log_comparison_output_path(path, &files)?;
    }

    let mut before = LogStore::new();
    let before_result = before.load_path(Path::new(&files[0]));
    let mut after = LogStore::new();
    let after_result = after.load_path(Path::new(&files[1]));
    let failures = [
        before_result
            .err()
            .map(|error| format!("读取发布前日志文件 {} 失败：{error}", files[0])),
        after_result
            .err()
            .map(|error| format!("读取发布后日志文件 {} 失败：{error}", files[1])),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if !failures.is_empty() {
        return Err(failures.join("；"));
    }
    let comparison = logloom::log_comparison::compare_error_logs(
        &files[0],
        &before.entries,
        &files[1],
        &after.entries,
    );

    let report = serde_json::to_string_pretty(&comparison)
        .map_err(|error| format!("序列化错误日志对比结果失败：{error}"))?;
    if let Some(path) = output {
        fs::write(&path, &report)
            .map_err(|error| format!("写入错误日志对比报告 {} 失败：{error}", path.display()))?;
        println!("错误日志对比报告已导出：{}", path.display());
        print_error_log_comparison_summary(&comparison);
    } else if json_output {
        println!("{report}");
    } else {
        print_error_log_comparison(&comparison);
    }
    Ok(())
}

fn validate_error_log_comparison_output_path(
    output_path: &Path,
    files: &[String],
) -> Result<(), String> {
    if files
        .iter()
        .any(|path| same_path(output_path, Path::new(path)))
    {
        return Err(format!(
            "错误日志对比报告不能覆盖输入日志文件：{}",
            output_path.display()
        ));
    }
    Ok(())
}

fn print_error_log_comparison_summary(comparison: &logloom::log_comparison::ErrorLogComparison) {
    println!(
        "错误组变化：新增 {}，消失 {}，次数增加 {}，次数减少 {}，未变化 {}",
        comparison.counts.added,
        comparison.counts.removed,
        comparison.counts.increased,
        comparison.counts.decreased,
        comparison.counts.unchanged
    );
    for (label, side) in [
        ("发布前", &comparison.before),
        ("发布后", &comparison.after),
    ] {
        if let Some(notice) = error_log_comparison_side_notice(label, side) {
            println!("{notice}");
        }
    }
    if let Some(notice) = error_log_comparison_notice(comparison) {
        println!("{notice}");
    }
}

fn error_log_comparison_side_notice(
    label: &str,
    side: &logloom::log_comparison::ErrorLogComparisonSide,
) -> Option<String> {
    if side.record_count == 0 {
        Some(format!(
            "{label}日志（{}）为空，无法从该侧确认错误模式；新增或消失分类仅按已读取到的记录判定。",
            side.source
        ))
    } else if side.unrecognized_records == side.record_count {
        Some(format!(
            "{label}日志（{}）有 {} 条记录，但均无法识别日志级别；未将其计入错误模式，新增或消失分类仅按另一侧可识别的记录判定。",
            side.source, side.record_count
        ))
    } else if side.unrecognized_records > 0 {
        Some(format!(
            "{label}日志（{}）有 {} 条记录的级别无法识别，未将其计入错误模式；新增或消失分类仅按可识别记录判定。",
            side.source, side.unrecognized_records
        ))
    } else if side.error_record_count > 0 {
        None
    } else {
        Some(format!(
            "{label}日志（{}）已读取 {} 条记录，但没有 ERROR、FATAL 或 CRITICAL 错误记录。",
            side.source, side.record_count
        ))
    }
}

fn error_log_comparison_notice(
    comparison: &logloom::log_comparison::ErrorLogComparison,
) -> Option<&'static str> {
    if comparison.before.error_record_count == 0 && comparison.after.error_record_count == 0 {
        Some("两侧日志均无可识别的错误记录，暂无错误分组可对比。")
    } else if comparison.counts.added == 0
        && comparison.counts.removed == 0
        && comparison.counts.increased == 0
        && comparison.counts.decreased == 0
    {
        Some("两侧错误分组及次数一致，未发现错误分组变化（无差异）。")
    } else {
        None
    }
}

fn print_error_log_comparison(comparison: &logloom::log_comparison::ErrorLogComparison) {
    for (label, side) in [
        ("发布前", &comparison.before),
        ("发布后", &comparison.after),
    ] {
        let time_range = match (
            side.timestamp_range.earliest.as_deref(),
            side.timestamp_range.latest.as_deref(),
        ) {
            (Some(earliest), Some(latest)) => format!("{earliest} 至 {latest}"),
            _ => "无可识别时间戳".to_string(),
        };
        let recognized_non_errors = side
            .record_count
            .saturating_sub(side.error_record_count + side.unrecognized_records);
        println!(
            "{label}：{}；时间范围：{}；共 {} 条记录，其中错误 {} 条、其他已识别级别 {} 条、未识别级别 {} 条",
            side.source,
            time_range,
            side.record_count,
            side.error_record_count,
            recognized_non_errors,
            side.unrecognized_records
        );
    }
    print_error_log_comparison_summary(comparison);
    println!("次数变化仅反映原始记录数，不代表错误率变化，也不推断发布导致故障。未识别级别的记录已计入总记录数，但未纳入错误分组。");

    for row in &comparison.rows {
        println!(
            "\n[{}] [{}] {}（发布前 {} 次 → 发布后 {} 次，差值 {:+}）",
            error_log_change_label(row.kind),
            row.level,
            row.normalized_key,
            row.before_count,
            row.after_count,
            row.delta
        );
        for (label, group) in [
            ("发布前", row.before.as_ref()),
            ("发布后", row.after.as_ref()),
        ] {
            if let Some(group) = group {
                for entry in group.entries.iter().take(3) {
                    println!(
                        "  {label} {}:{} | {}",
                        entry.source, entry.line_number, entry.raw
                    );
                }
                if group.entries.len() > 3 {
                    println!("  {label} 另有 {} 条相同分组记录", group.entries.len() - 3);
                }
                for location in error_log_source_locations(&group.entries) {
                    println!("  {label}全部位置：{location}");
                }
            }
        }
    }
}

fn error_log_source_locations(entries: &[LogEntry]) -> Vec<String> {
    let mut locations = BTreeMap::<&str, Vec<usize>>::new();
    for entry in entries {
        locations
            .entry(&entry.source)
            .or_default()
            .push(entry.line_number);
    }
    locations
        .into_iter()
        .map(|(source, mut line_numbers)| {
            line_numbers.sort_unstable();
            line_numbers.dedup();
            let line_numbers = line_numbers
                .into_iter()
                .map(|line_number| line_number.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            format!("{source}:{line_numbers}")
        })
        .collect()
}

fn error_log_change_label(kind: logloom::log_comparison::ErrorLogChangeKind) -> &'static str {
    use logloom::log_comparison::ErrorLogChangeKind;
    match kind {
        ErrorLogChangeKind::Added => "新增",
        ErrorLogChangeKind::Removed => "消失",
        ErrorLogChangeKind::Increased => "次数增加",
        ErrorLogChangeKind::Decreased => "次数减少",
        ErrorLogChangeKind::Unchanged => "未变化",
    }
}

fn print_error_log_compare_help() {
    println!(
        "logloom error-log-compare — 对比发布前后的错误分组\n\n用法：\n  logloom error-log-compare <发布前日志> <发布后日志> [--json | --output <报告路径>]\n  logloom 错误日志对比 <发布前日志> <发布后日志> [--json | --output <报告路径>]\n\n分组口径：\n  仅纳入 ERROR、FATAL、CRITICAL 记录，按错误级别、异常类型和规范化消息正文分组。异常类型取结构化异常字段或消息开头的异常名；归组时忽略大小写、折叠空白，并归一化日期时间及 request_id、trace_id 等显式请求编号，普通业务数字保留。来源文件和 service 不参与分组。\n  结果列出新增、消失、次数增加、次数减少和未变化的分组，按次数差的绝对值降序排列。文本每组每侧最多显示 3 条原始样例，并列出全部来源行号；JSON 保留完整原始记录。未识别级别的记录计入总数但不纳入错误分组。\n  两侧日志始终只读；报告不能覆盖任一输入日志，包括指向同一文件的符号链接或硬链接。次数变化是原始记录数变化，不代表错误率变化，也不自动推断发布导致故障。\n\n选项：\n  --json              将完整对比报告输出为 JSON\n  --output <路径>     将完整 JSON 报告写入文件，并在终端显示变化摘要（兼容 -o）\n  -h, --help          显示此帮助\n\n示例：\n  logloom error-log-compare ./发布前.log ./发布后.log\n  logloom error-log-compare ./发布前.log ./发布后.log --output ./对比报告.json"
    );
}

fn next_option_value(args: &[String], index: &mut usize, option: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("选项 {option} 需要一个时间值"))
}

fn run_request(args: &[String]) -> Result<(), String> {
    let mut field = None;
    let mut value = None;
    let mut paths = Vec::new();
    let mut help = false;
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => help = true,
            "--field" | "--字段" => {
                if field.is_some() {
                    return Err("选项 --field 只能指定一次".to_string());
                }
                field = Some(next_value(args, &mut index, argument)?);
            }
            "--value" | "--值" => {
                if value.is_some() {
                    return Err("选项 --value 只能指定一次".to_string());
                }
                value = Some(next_value(args, &mut index, argument)?);
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知请求选项：{value}\n运行 `logloom request --help` 查看用法"
                ));
            }
            path => paths.push(PathBuf::from(path)),
        }
        index += 1;
    }
    if help {
        print_request_help();
        return Ok(());
    }

    let field = field.ok_or_else(|| {
        "请求命令需要 --field 指定字段；运行 `logloom request --help` 查看用法".to_string()
    })?;
    let value = value.ok_or_else(|| {
        "请求命令需要 --value 指定编号；运行 `logloom request --help` 查看用法".to_string()
    })?;
    if field.trim().is_empty() {
        return Err("--field 的字段名不能为空".to_string());
    }
    if value.trim().is_empty() {
        return Err("--value 的编号不能为空".to_string());
    }
    if paths.is_empty() {
        return Err(
            "请求命令至少需要一个日志文件或目录；运行 `logloom request --help` 查看用法"
                .to_string(),
        );
    }

    let mut files = Vec::new();
    for path in &paths {
        collect_request_files(path, &mut files)?;
    }
    if files.is_empty() {
        return Err("指定目录中没有找到日志文件".to_string());
    }

    let mut store = LogStore::new();
    for path in &files {
        store
            .load_path(path)
            .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
    }
    let trail = build_request_thread(&store, &field, &value);
    print_request(&field, &trail);
    Ok(())
}

#[derive(Debug)]
struct TraceOptions {
    request_id: String,
    field: Option<String>,
    kind: Option<RequestIdentifierKind>,
    paths: Vec<PathBuf>,
    json: bool,
    html: Option<PathBuf>,
    help: bool,
}

fn parse_trace_options(args: &[String]) -> Result<TraceOptions, String> {
    let mut request_id = None;
    let mut field = None;
    let mut kind = None;
    let mut paths = Vec::new();
    let mut json = false;
    let mut html = None;
    let mut help = false;
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => help = true,
            "--json" => json = true,
            "--html" => {
                if html.is_some() {
                    return Err("选项 --html 只能指定一次".to_string());
                }
                html = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            "--request-id" | "--request_id" | "--请求编号" | "--请求标识" => {
                if request_id.is_some() {
                    return Err("选项 --request-id 只能指定一次".to_string());
                }
                request_id = Some(next_value(args, &mut index, argument)?);
            }
            "--field" | "--request-field" | "--request_field" | "--字段" | "--请求字段" => {
                if field.is_some() {
                    return Err("选项 --field 只能指定一次".to_string());
                }
                field = Some(next_value(args, &mut index, argument)?);
            }
            "--kind" | "--标识类型" => {
                if kind.is_some() {
                    return Err("选项 --kind 只能指定一次".to_string());
                }
                kind = Some(
                    next_value(args, &mut index, argument)?
                        .parse::<RequestIdentifierKind>()
                        .map_err(|_| "标识类型必须是 request_id 或 trace_id".to_string())?,
                );
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知请求追踪选项：{value}\n运行 `logloom trace --help` 查看用法"
                ));
            }
            path => paths.push(PathBuf::from(path)),
        }
        index += 1;
    }

    let request_id = request_id.unwrap_or_default();
    if field.is_some() && kind.is_some() {
        return Err("--field 与 --kind 不能同时使用".to_string());
    }
    Ok(TraceOptions {
        request_id,
        field,
        kind,
        paths,
        json,
        html,
        help,
    })
}

fn run_trace(args: &[String]) -> Result<(), String> {
    let options = parse_trace_options(args)?;
    if options.help {
        print_trace_help();
        return Ok(());
    }
    if options.json && options.html.is_some() {
        return Err("选项 --html 与 --json 不能同时使用".to_string());
    }
    if options.request_id.trim().is_empty() {
        return Err(
            "trace 命令需要 --request-id 指定编号；运行 `logloom trace --help` 查看用法"
                .to_string(),
        );
    }
    if options
        .field
        .as_deref()
        .is_some_and(|field| field.trim().is_empty())
    {
        return Err("--field 的字段名不能为空".to_string());
    }
    if options.paths.is_empty() {
        return Err(
            "trace 命令至少需要一个日志文件或目录；运行 `logloom trace --help` 查看用法"
                .to_string(),
        );
    }

    let mut files = Vec::new();
    for path in &options.paths {
        collect_request_files(path, &mut files)?;
    }
    if files.is_empty() {
        return Err("指定目录中没有找到日志文件".to_string());
    }

    let mut store = LogStore::new();
    for path in &files {
        store
            .load_path(path)
            .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
    }
    let (field, trail) = if let Some(field) = options.field.as_deref() {
        (
            field,
            build_request_thread(&store, field, &options.request_id),
        )
    } else if let Some(kind) = options.kind.as_ref() {
        let field = match kind {
            RequestIdentifierKind::RequestId => "request_id",
            RequestIdentifierKind::TraceId => "trace_id",
        };
        (
            field,
            build_request_timeline_for(
                &store,
                &RequestIdentifier {
                    kind: kind.clone(),
                    value: options.request_id.clone(),
                },
            ),
        )
    } else {
        (
            "request_id",
            build_request_thread(&store, "request_id", &options.request_id),
        )
    };
    if let Some(report_path) = &options.html {
        if let Ok(canonical_report_path) = fs::canonicalize(report_path) {
            if files
                .iter()
                .filter_map(|path| fs::canonicalize(path).ok())
                .any(|path| path == canonical_report_path)
            {
                return Err("HTML 报告路径不能覆盖输入日志文件".to_string());
            }
        }
        let stacktraces = events_from_store(&store);
        let report = render_request_trail_html(&trail, &stacktraces);
        fs::write(report_path, report)
            .map_err(|error| format!("写入 HTML 报告 {} 失败：{error}", report_path.display()))?;
        println!("已导出离线请求追踪报告：{}", report_path.display());
        println!("注意：报告可能包含原始日志中的敏感内容，请妥善保管。");
    } else if options.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&trail)
                .map_err(|error| format!("序列化请求追踪结果失败：{error}"))?
        );
    } else {
        print_request(field, &trail);
    }
    Ok(())
}

fn collect_request_files(path: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("读取路径 {} 失败：{error}", path.display()))?;
    if metadata.is_file() {
        files.push(path.to_path_buf());
        return Ok(());
    }
    if !metadata.is_dir() {
        return Err(format!("路径既不是普通文件也不是目录：{}", path.display()));
    }

    let entries = std::fs::read_dir(path)
        .map_err(|error| format!("读取目录 {} 失败：{error}", path.display()))?;
    let mut entries = entries
        .map(|entry| entry.map_err(|error| format!("读取目录 {} 失败：{error}", path.display())))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let entry_path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|error| format!("读取路径 {} 失败：{error}", entry_path.display()))?;
        if file_type.is_dir() {
            collect_request_files(&entry_path, files)?;
        } else if file_type.is_file()
            || (file_type.is_symlink()
                && std::fs::metadata(&entry_path).is_ok_and(|metadata| metadata.is_file()))
        {
            files.push(entry_path);
        }
    }
    Ok(())
}

fn print_request(field: &str, trail: &logloom::request_trail::RequestTrail) {
    println!("请求字段：{field} = {}", trail.request_id);
    if let Some(span) = &trail.observed_time_span {
        println!(
            "观测时间跨度：{} 至 {}（{:.3} 秒）",
            span.start, span.end, span.duration_seconds
        );
    } else {
        println!("观测时间跨度：不可用（匹配记录不足或没有可识别时间）");
    }
    let total = trail.events.len() + trail.undated_events.len();
    println!("匹配记录：{total} 条");
    for event in &trail.events {
        print_request_event(event);
    }
    for event in &trail.undated_events {
        print_request_event(event);
    }
    if total == 0 {
        println!("没有找到字段和值都精确匹配的记录");
    }
}

fn print_request_event(event: &logloom::request_trail::RequestEvent) {
    println!("\n来源：{}:{}", event.source, event.line_number);
    println!("时间：{}", event.timestamp.as_deref().unwrap_or("未知"));
    println!("级别：{}", event.level.as_deref().unwrap_or("未知"));
    println!("消息：{}", event.message);
    println!("原始日志位置：{}:{}", event.source, event.line_number);
    println!("原始日志：{}", event.raw);
}

fn print_request_help() {
    println!(
        "logloom request — 按字段和值精确查找请求记录\n\n用法：\n  logloom request --field <字段> --value <编号> <日志文件或目录...>\n  logloom 请求 --字段 <字段> --值 <编号> <日志文件或目录...>\n\n说明：\n  递归读取目录中的日志文件，按字段和值精确匹配 JSON 字段或文本键值。结果展示来源位置、时间、级别、消息和原始日志；时间跨度只根据可识别时间的匹配记录计算。\n\n示例：\n  logloom request --field request_id --value req-42 ./logs\n  logloom request --field trace_id --value trace-17 ./api.log ./worker-logs"
    );
}

fn print_trace_help() {
    println!(
        "logloom trace — 按请求编号汇总跨文件日志轨迹\n\n用法：\n  logloom trace --request-id <编号> [--field <字段> | --kind request_id|trace_id] [--json | --html <路径>] <日志文件或目录...>\n  logloom 追踪 --请求编号 <编号> [--请求字段 <字段> | --标识类型 request_id|trace_id] [--json | --html <路径>] <日志文件或目录...>\n\n选项：\n  --request-id <编号>   要查找的请求编号（必填）\n  --field <字段>        要匹配的 JSON 或文本字段，支持点号嵌套路径\n  --kind <类型>         精确指定标识类型：request_id 或 trace_id\n  --json                以 JSON 输出事件及来源行号\n  --html <路径>         导出可离线查看的单文件 HTML 报告（与 --json 互斥）\n  -h, --help            显示此帮助\n\n说明：\n  递归读取日志文件，按字段和值精确匹配 JSON 字段或文本键值。可用点号指定嵌套字段，例如 context.tenant。--field 与 --kind 不能同时使用；省略两者时默认按 request_id 匹配。带时间的记录按时间升序展示并计算时间跨度；没有可识别时间的记录单独列出。HTML 报告保留来源文件名、原始行号及相邻的完整错误堆栈，可在无网络环境中搜索和筛选。报告可能包含原始日志中的敏感内容，请妥善保管。\n\n示例：\n  logloom trace --request-id req-42 ./logs\n  logloom trace --request-id trace-17 --kind trace_id ./api.log ./worker.log --json\n  logloom trace --request-id acme --field context.tenant ./app.log --html ./acme.html"
    );
}

fn run_json_filter(args: &[String]) -> Result<(), String> {
    let mut field = None;
    let mut value = None;
    let mut output = None;
    let mut paths = Vec::new();
    let mut help = false;
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => help = true,
            "--field" | "--字段" => {
                if field.is_some() {
                    return Err("选项 --field 只能指定一次".to_string());
                }
                field = Some(next_value(args, &mut index, argument)?);
            }
            "--value" | "--值" => {
                if value.is_some() {
                    return Err("选项 --value 只能指定一次".to_string());
                }
                value = Some(next_value(args, &mut index, argument)?);
            }
            "--output" | "--输出" => {
                if output.is_some() {
                    return Err("选项 --output 只能指定一次".to_string());
                }
                let path = next_value(args, &mut index, argument)?;
                if path.trim().is_empty() {
                    return Err("选项 --output 需要一个有效的文件路径".to_string());
                }
                output = Some(PathBuf::from(path));
            }
            option if option.starts_with('-') => {
                return Err(format!(
                    "未知 JSON 字段筛选选项：{option}\n运行 `logloom json-filter --help` 查看用法"
                ));
            }
            path => paths.push(PathBuf::from(path)),
        }
        index += 1;
    }
    if help {
        print_json_filter_help();
        return Ok(());
    }

    let field = field.ok_or_else(|| {
        "JSON 字段筛选需要 --field 指定字段；运行 `logloom json-filter --help` 查看用法".to_string()
    })?;
    let value = value.ok_or_else(|| {
        "JSON 字段筛选需要 --value 指定值；运行 `logloom json-filter --help` 查看用法".to_string()
    })?;
    if field.trim().is_empty() {
        return Err("--field 的字段名不能为空".to_string());
    }
    if paths.is_empty() {
        return Err(
            "JSON 字段筛选至少需要一个日志文件或目录；运行 `logloom json-filter --help` 查看用法"
                .to_string(),
        );
    }

    let mut files = Vec::new();
    for path in &paths {
        collect_request_files(path, &mut files)?;
    }
    if files.is_empty() {
        return Err("指定目录中没有找到日志文件".to_string());
    }
    if let Some(output_path) = &output {
        if files.iter().any(|path| same_path(output_path, path)) {
            return Err(format!(
                "JSONL 导出文件不能覆盖输入日志：{}",
                output_path.display()
            ));
        }
    }
    let mut output_file = output
        .as_ref()
        .map(|path| {
            File::create(path)
                .map_err(|error| format!("创建 JSONL 导出文件 {} 失败：{error}", path.display()))
        })
        .transpose()?;

    let mut valid_lines = 0usize;
    let mut fields_found = 0usize;
    let mut matched_lines = 0usize;
    for path in &files {
        let file = File::open(path)
            .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
        for (line_index, line) in BufReader::new(file).lines().enumerate() {
            let line_number = line_index + 1;
            let raw = line.map_err(|error| {
                format!(
                    "读取日志文件 {} 第 {line_number} 行失败：{error}",
                    path.display()
                )
            })?;
            if raw.trim().is_empty() {
                continue;
            }
            let json: serde_json::Value = match serde_json::from_str(&raw) {
                Ok(json) => json,
                Err(error) => {
                    println!("JSON 格式错误：{}:{line_number}: {error}", path.display());
                    continue;
                }
            };
            valid_lines += 1;
            let Some(field_value) = json_value_at_path(&json, &field) else {
                continue;
            };
            fields_found += 1;
            if json_scalar_matches(field_value, &value) {
                println!("{}:{line_number}: {raw}", path.display());
                if let Some(file) = output_file.as_mut() {
                    writeln!(file, "{raw}")
                        .map_err(|error| format!("写入 JSONL 导出文件失败：{error}"))?;
                }
                matched_lines += 1;
            }
        }
    }
    if let Some(file) = output_file.as_mut() {
        file.flush()
            .map_err(|error| format!("完成 JSONL 导出文件失败：{error}"))?;
    }

    if matched_lines > 0 {
        println!("匹配记录：{matched_lines} 条");
    } else if valid_lines == 0 {
        println!("没有可筛选的有效 JSON 日志行。");
    } else if fields_found == 0 {
        println!("字段“{field}”在有效 JSON 日志行中不存在。");
    } else {
        println!("没有找到匹配记录：字段“{field}”的值不等于“{value}”。");
    }
    if let Some(output_path) = output {
        println!(
            "已导出匹配记录：{matched_lines} 条 -> {}",
            output_path.display()
        );
    }
    Ok(())
}

fn json_value_at_path<'a>(
    value: &'a serde_json::Value,
    field: &str,
) -> Option<&'a serde_json::Value> {
    field
        .split('.')
        .try_fold(value, |current, part| match current {
            serde_json::Value::Object(object) => object.get(part),
            serde_json::Value::Array(items) => part
                .parse::<usize>()
                .ok()
                .and_then(|index| items.get(index)),
            _ => None,
        })
}

fn json_scalar_matches(value: &serde_json::Value, expected: &str) -> bool {
    match value {
        serde_json::Value::String(value) => value == expected,
        serde_json::Value::Number(value) => value.to_string() == expected,
        serde_json::Value::Bool(value) => value.to_string() == expected,
        serde_json::Value::Null => expected == "null",
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => false,
    }
}

fn print_json_filter_help() {
    println!(
        "logloom json-filter — 按 JSON 字段和值筛选原始日志行\n\n用法：\n  logloom json-filter <日志文件或目录...> --field <字段路径> --value <值> [--output <JSONL 文件>]\n  logloom JSON筛选 <日志文件或目录...> --字段 <字段路径> --值 <值> [--输出 <JSONL 文件>]\n\n选项：\n  --field <字段路径>   精确匹配的 JSON 字段，支持点号嵌套路径和数组下标\n  --value <值>         精确匹配的字符串、数字、布尔值或 null\n  --output <文件>      将命中记录按原始内容导出为 JSON Lines 文件（兼容 --输出）\n  -h, --help           显示此帮助\n\n说明：\n  递归读取日志目录，逐行解析 JSON，并按字段路径和标量值精确匹配。匹配结果保留来源、原始行号和原始日志内容；格式错误的 JSON 行会提示来源行号及解析错误并跳过。指定导出文件时，只写入匹配记录的原始 JSON 行；没有匹配记录时会创建空文件。导出文件不能覆盖输入日志。\n\n示例：\n  logloom json-filter ./app.jsonl --field level --value ERROR\n  logloom json-filter ./logs --field context.service --value payments --output ./payments.jsonl"
    );
}

#[derive(Debug, Default)]
struct MarkdownRequestTimelineOptions {
    request_id: Option<String>,
    kind: Option<RequestIdentifierKind>,
    inputs: Vec<PathBuf>,
    output: Option<PathBuf>,
    help: bool,
}

fn is_markdown_request_timeline_invocation(args: &[String]) -> bool {
    args.is_empty()
        || args
            .first()
            .is_some_and(|argument| matches!(argument.as_str(), "-h" | "--help"))
        || args.iter().any(|argument| {
            matches!(
                argument.as_str(),
                "--request-id"
                    | "--request_id"
                    | "--请求编号"
                    | "--input"
                    | "--输入"
                    | "--output"
                    | "--输出"
            )
        })
}

fn parse_markdown_request_timeline_options(
    args: &[String],
) -> Result<MarkdownRequestTimelineOptions, String> {
    let mut options = MarkdownRequestTimelineOptions::default();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--request-id" | "--request_id" | "--请求编号" => {
                if options.request_id.is_some() {
                    return Err("选项 --request-id 只能指定一次".to_string());
                }
                options.request_id = Some(next_value(args, &mut index, argument)?);
            }
            "--kind" | "--标识类型" => {
                if options.kind.is_some() {
                    return Err("选项 --kind 只能指定一次".to_string());
                }
                options.kind = Some(
                    next_value(args, &mut index, argument)?
                        .parse::<RequestIdentifierKind>()
                        .map_err(|_| "标识类型必须是 request_id 或 trace_id".to_string())?,
                );
            }
            "--input" | "--输入" => {
                let path = next_value(args, &mut index, argument)?;
                if path.starts_with('-') || path.trim().is_empty() {
                    return Err("选项 --input 需要一个有效的文件或目录路径".to_string());
                }
                options.inputs.push(PathBuf::from(path));
            }
            "--output" | "--输出" => {
                if options.output.is_some() {
                    return Err("选项 --output 只能指定一次".to_string());
                }
                options.output = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知请求时间线选项：{value}\n运行 `logloom timeline --help` 查看用法"
                ));
            }
            value => return Err(format!("请求时间线命令不接受位置参数：{value}")),
        }
        index += 1;
    }
    Ok(options)
}

fn run_markdown_request_timeline(args: &[String]) -> Result<(), String> {
    let options = parse_markdown_request_timeline_options(args)?;
    if options.help {
        print_markdown_request_timeline_help();
        return Ok(());
    }
    let request_id = options
        .request_id
        .filter(|request_id| !request_id.trim().is_empty())
        .ok_or_else(|| "timeline 命令需要 --request-id 指定请求编号".to_string())?;
    if options.inputs.is_empty() {
        return Err("timeline 命令至少需要一个 --input 文件或目录".to_string());
    }
    let output = options
        .output
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| "timeline 命令需要 --output 指定 Markdown 文件路径".to_string())?;

    let mut files = Vec::new();
    for input in &options.inputs {
        collect_request_files(input, &mut files)?;
    }
    if files.is_empty() {
        return Err("指定目录中没有找到日志文件".to_string());
    }
    validate_markdown_request_timeline_output_path(&output, &options.inputs, &files)?;

    let mut store = LogStore::new();
    for path in &files {
        store
            .load_path(path)
            .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
    }
    let trail = if let Some(kind) = options.kind {
        build_request_timeline_for(
            &store,
            &RequestIdentifier {
                kind,
                value: request_id,
            },
        )
    } else {
        build_request_timeline(&store, &request_id)
    };
    let markdown = render_request_timeline_markdown(&trail);
    fs::write(&output, markdown)
        .map_err(|error| format!("写入请求时间线 {} 失败：{error}", output.display()))?;
    println!(
        "请求时间线已导出（{} 条）：{}",
        trail.events.len() + trail.undated_events.len(),
        output.display()
    );
    Ok(())
}

fn validate_markdown_request_timeline_output_path(
    output: &Path,
    inputs: &[PathBuf],
    files: &[PathBuf],
) -> Result<(), String> {
    if output.is_dir() {
        return Err(format!(
            "请求时间线输出路径不能是目录：{}",
            output.display()
        ));
    }
    if inputs
        .iter()
        .chain(files)
        .any(|input| same_path(output, input))
    {
        return Err(format!(
            "请求时间线输出不能覆盖输入日志：{}",
            output.display()
        ));
    }
    Ok(())
}

fn print_markdown_request_timeline_help() {
    println!(
        "logloom timeline — 按请求编号生成 Markdown 时间线\n\n用法：\n  logloom timeline --request-id <编号> [--kind request_id|trace_id] --input <文件或目录> [--input <文件或目录>...] --output <路径>\n\n选项：\n  --request-id <编号>       要查询的 request_id 或 trace_id 值\n  --kind <类型>             精确指定标识类型：request_id 或 trace_id\n  --input <文件或目录>      日志文件或递归读取的目录，可重复指定\n  --output <路径>           写入 Markdown 文件\n  -h, --help                显示此帮助\n\n事件按时间排列，保留重复匹配记录；无匹配时仍生成空时间线。\n\n示例：\n  logloom timeline --request-id req-42 --kind request_id --input ./api.log --input ./worker-logs --output ./req-42.md\n  logloom timeline --request-id trace-17 --kind trace_id --input ./api.log --output ./trace-17.md"
    );
}

fn run_request_trail(args: &[String]) -> Result<(), String> {
    let mut request_id = None;
    let mut files = Vec::new();
    let mut field = None;
    let mut text_pattern = None;
    let mut identifier_kind = None;
    let mut json = false;
    let mut help = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => help = true,
            "--json" => json = true,
            "--field" | "--字段" => {
                index += 1;
                field = Some(
                    args.get(index)
                        .ok_or_else(|| "选项 --field 需要一个字段名".to_string())?
                        .clone(),
                );
            }
            "--pattern" | "--文本规则" => {
                index += 1;
                text_pattern = Some(
                    args.get(index)
                        .ok_or_else(|| "选项 --pattern 需要一个正则表达式".to_string())?
                        .clone(),
                );
            }
            "--kind" | "--标识类型" => {
                index += 1;
                identifier_kind = Some(
                    args.get(index)
                        .ok_or_else(|| "选项 --kind 需要 request_id 或 trace_id".to_string())?
                        .parse::<RequestIdentifierKind>()
                        .map_err(|_| "标识类型必须是 request_id 或 trace_id".to_string())?,
                );
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知请求轨迹选项：{value}\n运行 `logloom request-trail --help`（或 `request-timeline --help`）查看用法"
                ));
            }
            value if request_id.is_none() => request_id = Some(value.to_string()),
            value => files.push(value.to_string()),
        }
        index += 1;
    }
    if help {
        print_request_trail_help();
        return Ok(());
    }
    let request_id = request_id.ok_or_else(|| {
        "请求轨迹命令需要编号和至少一个日志文件；运行 `logloom request-trail --help`（或 `request-timeline --help`）查看用法"
            .to_string()
    })?;
    if files.is_empty() {
        return Err("请求轨迹命令至少需要一个日志文件".to_string());
    }
    if field
        .as_deref()
        .is_some_and(|field| field.trim().is_empty())
    {
        return Err("--field 的字段名不能为空".to_string());
    }
    if field.is_some() && identifier_kind.is_some() {
        return Err("--field 与 --kind 不能同时使用".to_string());
    }
    if field.is_some() && text_pattern.is_some() {
        return Err("--field 与 --pattern 不能同时使用".to_string());
    }
    if text_pattern.is_some() && identifier_kind.is_some() {
        return Err("--pattern 与 --kind 不能同时使用".to_string());
    }

    let mut store = LogStore::new();
    for path in files {
        store
            .load_path(std::path::Path::new(&path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }
    let trail = if let Some(field) = field.as_deref() {
        build_request_thread(&store, field, &request_id)
    } else if let Some(pattern) = text_pattern.as_deref() {
        build_request_trail(&store, &request_id, Some(pattern))
            .map_err(|error| format!("解析文本编号规则失败：{error}"))?
    } else if let Some(kind) = identifier_kind {
        build_request_timeline_for(
            &store,
            &RequestIdentifier {
                kind,
                value: request_id.clone(),
            },
        )
    } else {
        build_request_timeline(&store, &request_id)
    };
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&trail)
                .map_err(|error| format!("序列化请求轨迹失败：{error}"))?
        );
    } else {
        print_request_trail(&trail);
    }
    Ok(())
}

#[derive(Debug)]
struct ErrorTimelineOptions {
    files: Vec<String>,
    window_seconds: u64,
    source: Option<String>,
    service: Option<String>,
    level: Option<String>,
    from: Option<String>,
    to: Option<String>,
    format: Option<String>,
    output: Option<PathBuf>,
    help: bool,
}

fn run_error_timeline(args: &[String]) -> Result<(), String> {
    let options = parse_error_timeline_options(args)?;
    if options.help {
        print_error_timeline_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "错误时间线至少需要一个日志文件；运行 `logloom error-timeline --help` 查看用法"
                .to_string(),
        );
    }
    if let Some(output_path) = options.output.as_deref() {
        validate_error_timeline_output_path(output_path, &options.files)?;
    }

    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let filter = ErrorTimelineFilter {
        window_seconds: options.window_seconds,
        source: options.source,
        service: options.service,
        level: options.level,
        from: options.from,
        to: options.to,
    };
    let timeline = build_error_timeline(&store.entries, &filter)
        .map_err(|error| format!("生成错误时间线失败：{error}"))?;
    let mut rendered = match options.format.as_deref().unwrap_or("markdown") {
        "json" => serde_json::to_string_pretty(&timeline)
            .map_err(|error| format!("序列化错误时间线失败：{error}"))?,
        "markdown" => render_error_timeline_markdown(&timeline, &filter),
        _ => unreachable!("error-timeline parser validates --format"),
    };
    if !rendered.ends_with('\n') {
        rendered.push('\n');
    }

    if let Some(output) = options.output {
        std::fs::write(&output, rendered)
            .map_err(|error| format!("写入错误时间线文件 {} 失败：{error}", output.display()))?;
        println!("错误时间线已输出到 {}", output.display());
    } else {
        print!("{rendered}");
    }
    Ok(())
}

fn run_error_trend(args: &[String]) -> Result<(), String> {
    let options = parse_error_trend_options(args)?;
    if options.help {
        print_error_trend_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "错误趋势至少需要一个日志文件；运行 `logloom error-trend --help` 查看用法".to_string(),
        );
    }
    if let Some(output_path) = options.output.as_deref() {
        validate_error_trend_output_path(output_path, &options.files)?;
    }

    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let filter = ErrorTrendFilter {
        window_seconds: options.window_seconds,
        source: options.source,
        service: options.service,
        level: options.level,
        from: options.from,
        to: options.to,
        top: options.top,
    };
    let trend = build_error_trend(&store.entries, &filter)
        .map_err(|error| format!("生成错误趋势失败：{error}"))?;
    let mut rendered = match options.format.as_deref().unwrap_or("table") {
        "json" => serde_json::to_string_pretty(&trend)
            .map_err(|error| format!("序列化错误趋势失败：{error}"))?,
        "table" => render_error_trend_table(&trend),
        _ => unreachable!("error-trend parser validates --format"),
    };
    if !rendered.ends_with('\n') {
        rendered.push('\n');
    }

    if let Some(output) = options.output {
        std::fs::write(&output, rendered)
            .map_err(|error| format!("写入错误趋势文件 {} 失败：{error}", output.display()))?;
        println!("错误趋势已输出到 {}", output.display());
    } else {
        print!("{rendered}");
    }
    Ok(())
}

fn run_error_peaks(args: &[String]) -> Result<(), String> {
    let options = parse_error_peaks_options(args)?;
    if options.help {
        print_error_peaks_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "错误高峰至少需要一个日志文件；运行 `logloom peaks --help` 查看用法".to_string(),
        );
    }

    let mut store = LogStore::new();
    for path in &options.files {
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let peaks = error_peaks_for_options(&store.entries, &options);
    print!(
        "{}",
        render_error_peaks(&peaks, options.from.as_deref(), options.to.as_deref())
    );
    Ok(())
}

fn error_peaks_for_options(
    entries: &[LogEntry],
    options: &ErrorPeaksOptions,
) -> logloom::error_peaks::ErrorPeaks {
    build_error_peaks_with_filter(
        entries,
        &ErrorPeaksFilter {
            granularity: options.granularity,
            from: options
                .from
                .as_deref()
                .and_then(logloom::time_navigation::parse_timestamp),
            to: options
                .to
                .as_deref()
                .and_then(logloom::time_navigation::inclusive_timestamp_upper_bound),
        },
    )
}

fn run_time_bucket_summary(args: &[String]) -> Result<(), String> {
    let options = parse_time_bucket_summary_options(args)?;
    if options.help {
        print_time_bucket_summary_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "时间区间汇总至少需要一个日志文件；运行 `logloom time-bucket-summary --help` 查看用法"
                .to_string(),
        );
    }
    if let Some(output_path) = options.output.as_deref() {
        validate_time_bucket_summary_output_path(output_path, &options.files)?;
    }

    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let summary = logloom::time_bucket_summary::build_time_bucket_summary(
        &store.entries,
        options.window_seconds,
    )
    .map_err(|error| format!("生成时间区间汇总失败：{error}"))?;
    let format = options.format.as_deref().unwrap_or("table");
    let mut rendered = match format {
        "json" => serde_json::to_string_pretty(&summary)
            .map_err(|error| format!("序列化时间区间汇总失败：{error}"))?,
        "table" => render_time_bucket_summary_table(&summary),
        _ => unreachable!("time-bucket-summary parser validates --format"),
    };
    if !rendered.ends_with('\n') {
        rendered.push('\n');
    }

    if let Some(output) = options.output {
        std::fs::write(&output, rendered)
            .map_err(|error| format!("写入时间区间汇总文件 {} 失败：{error}", output.display()))?;
        println!("时间区间汇总已输出到 {}", output.display());
    } else {
        print!("{rendered}");
    }
    Ok(())
}

fn render_time_bucket_summary_table(
    summary: &logloom::time_bucket_summary::TimeBucketSummary,
) -> String {
    let mut table = String::new();
    let _ = writeln!(table, "时间区间汇总（窗口：{} 秒）", summary.window_seconds);
    let _ = writeln!(
        table,
        "输入记录：{} 条 | 有效时间戳：{} 条 | 无有效时间戳：{} 条",
        summary.input_count, summary.timestamped_count, summary.untimestamped_count
    );
    let _ = writeln!(
        table,
        "错误数按 ERROR、FATAL、CRITICAL 合计；错误峰值指该窗口内错误数最高的区间。"
    );
    if summary.buckets.is_empty() {
        let _ = writeln!(table, "没有可汇总的时间区间：未发现可解析的日志时间戳。");
        return table;
    }

    let _ = writeln!(
        table,
        "\nUTC 起止区间 | 总数 | 各级别计数 | 未知级别 | 错误数"
    );
    let _ = writeln!(table, "--- | ---: | --- | ---: | ---:");
    for bucket in &summary.buckets {
        let levels = if bucket.levels.is_empty() {
            "无".to_string()
        } else {
            bucket
                .levels
                .iter()
                .map(|(level, count)| format!("{}={count}", escape_text_table_cell(level)))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let _ = writeln!(
            table,
            "[{}, {}) | {} | {} | {} | {}",
            format_error_timeline_timestamp(bucket.bucket_start),
            format_error_timeline_timestamp(bucket.bucket_end),
            bucket.count,
            levels,
            bucket.unknown_level_count,
            bucket.error_count
        );
    }

    if let Some(peak) = &summary.peak_error_bucket {
        let _ = writeln!(
            table,
            "\n错误峰值：[{}, {})，{} 条错误",
            format_error_timeline_timestamp(peak.bucket_start),
            format_error_timeline_timestamp(peak.bucket_end),
            peak.count
        );
    } else {
        let _ = writeln!(table, "\n错误峰值：没有包含错误记录的时间区间。");
    }
    table
}

#[derive(Debug)]
struct TimeBucketSummaryOptions {
    files: Vec<String>,
    window_seconds: u64,
    format: Option<String>,
    output: Option<PathBuf>,
    help: bool,
}

fn parse_time_bucket_summary_options(args: &[String]) -> Result<TimeBucketSummaryOptions, String> {
    let mut options = TimeBucketSummaryOptions {
        files: Vec::new(),
        window_seconds: parse_window_seconds("1h")
            .expect("default time bucket summary window is valid"),
        format: None,
        output: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--window" | "--窗口" => {
                let value = next_value(args, &mut index, argument)?;
                options.window_seconds = parse_window_seconds(&value)
                    .map_err(|error| format!("选项 {argument} 无效：{error}"))?;
            }
            "--format" | "--格式" => {
                let value = next_value(args, &mut index, argument)?
                    .trim()
                    .to_ascii_lowercase();
                set_time_bucket_summary_format(&mut options.format, &value)?;
            }
            "--json" => set_time_bucket_summary_format(&mut options.format, "json")?,
            "--output" | "--输出" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空文件路径"));
                }
                if options.output.is_some() {
                    return Err("选项 --output 只能指定一次".to_string());
                }
                options.output = Some(PathBuf::from(value));
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知时间区间汇总选项：{value}\n运行 `logloom time-bucket-summary --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }
    Ok(options)
}

fn set_time_bucket_summary_format(format: &mut Option<String>, value: &str) -> Result<(), String> {
    if !matches!(value, "json" | "table") {
        return Err("时间区间汇总格式必须是 json 或 table".to_string());
    }
    if format.as_deref().is_some_and(|existing| existing != value) {
        return Err("--json 与 --format 指定的输出格式冲突".to_string());
    }
    *format = Some(value.to_string());
    Ok(())
}

fn validate_time_bucket_summary_output_path(
    output_path: &Path,
    input_files: &[String],
) -> Result<(), String> {
    if input_files
        .iter()
        .filter(|path| path.as_str() != "-")
        .any(|path| same_path(output_path, Path::new(path)))
    {
        return Err(format!(
            "时间区间汇总输出文件不能覆盖输入日志：{}",
            output_path.display()
        ));
    }
    Ok(())
}

fn print_time_bucket_summary_help() {
    println!(
        "logloom time-bucket-summary / 时间区间汇总 — 按 UTC 固定窗口汇总日志数量与级别\n\n用法：\n  logloom time-bucket-summary <日志文件...> [选项]\n  logloom 时间区间汇总 <日志文件...> [选项]\n\n选项：\n  --window <时间>      时间窗口，默认 1h；支持秒、分钟、小时和天\n  --format <格式>      输出 table 或 json，默认 table\n  --json               输出 JSON\n  --output <路径>      写入指定文件；省略时输出到标准输出\n  -h、--help           显示此帮助\n\n无时间戳或时间戳无法解析的记录计入无有效时间戳数，不进入时间区间。错误数按 ERROR、FATAL 和 CRITICAL 统计。\n\n示例：\n  logloom time-bucket-summary ./api.log ./worker.log --window 1h\n  logloom 时间区间汇总 ./app.jsonl --window 30m --json --output ./summary.json"
    );
}

fn render_error_peaks(
    peaks: &logloom::error_peaks::ErrorPeaks,
    from: Option<&str>,
    to: Option<&str>,
) -> String {
    let mut output = String::new();
    let _ = writeln!(
        output,
        "统计时间范围：{}",
        format_error_peaks_scope(from, to)
    );
    let _ = writeln!(
        output,
        "统计口径：仅统计解析出的 ERROR、FATAL、CRITICAL；有效时间按包含边界筛选，无有效时间错误始终单独计数。"
    );
    let _ = writeln!(output, "错误记录总数：{}", peaks.total_error_count);
    let _ = writeln!(
        output,
        "有效时间错误记录：{}",
        peaks.timestamped_error_count
    );
    let _ = writeln!(
        output,
        "无有效时间错误记录：{}",
        peaks.untimestamped_error_count
    );
    if peaks.total_error_count == 0 {
        let _ = writeln!(
            output,
            "{}",
            if from.is_some() || to.is_some() {
                "指定时间范围内未发现 ERROR、FATAL 或 CRITICAL 记录。"
            } else {
                "未发现 ERROR、FATAL 或 CRITICAL 记录。"
            }
        );
        return output;
    }

    let _ = writeln!(
        output,
        "错误高峰（{}，UTC 固定窗口）：",
        peaks.granularity.label()
    );
    if peaks.peaks.is_empty() {
        let _ = writeln!(output, "没有可解析时间戳的错误记录，无法形成时间桶。");
        return output;
    }
    for peak in &peaks.peaks {
        let _ = writeln!(
            output,
            "{} | {} 条 | 代表来源：{}:{}",
            format_error_peak_timestamp(peak.bucket_start),
            peak.count,
            peak.first_source,
            peak.first_line_number
        );
        let _ = writeln!(output, "代表日志：{}", peak.representative_raw);
        let _ = writeln!(
            output,
            "上下文命令：logloom context --file {} --line {}",
            shell_quote(&peak.first_source),
            peak.first_line_number
        );
    }
    output
}

fn format_error_peaks_scope(from: Option<&str>, to: Option<&str>) -> String {
    match (from, to) {
        (Some(from), Some(to)) => format!("{from} 至 {to}（边界均包含）"),
        (Some(from), None) => format!("{from} 及之后（包含起点；终点不限）"),
        (None, Some(to)) => format!("截至 {to}（包含终点；起点不限）"),
        (None, None) => "全部时间（未指定时间边界）".to_string(),
    }
}

fn format_error_peak_timestamp(timestamp: f64) -> String {
    let formatted = format_error_timeline_timestamp(timestamp);
    match formatted.strip_suffix(".000Z") {
        Some(without_milliseconds) => format!("{without_milliseconds}Z"),
        None => formatted,
    }
}

fn render_error_trend_table(trend: &logloom::error_trend::ErrorTrend) -> String {
    let mut table = String::new();
    let _ = writeln!(table, "错误趋势（时间窗口：{} 秒）", trend.window_seconds);
    let _ = writeln!(
        table,
        "匹配错误：{} 条 | 已分桶：{} 条 | 无法解析时间戳：{} 条",
        trend.matched_count, trend.timestamped_count, trend.untimestamped_count
    );
    if trend.input_count == 0 {
        let _ = writeln!(table, "输入日志为空。");
    } else if trend.matched_count == 0 {
        let _ = writeln!(
            table,
            "没有符合筛选条件的错误记录。输入日志共 {} 条。",
            trend.input_count
        );
    }

    if let Some(peak) = &trend.peak_window {
        let _ = writeln!(
            table,
            "峰值窗口：[{}, {})，{} 条",
            format_error_timeline_timestamp(peak.bucket_start),
            format_error_timeline_timestamp(peak.bucket_end),
            peak.count
        );
    } else {
        let _ = writeln!(table, "峰值窗口：无可分桶的错误记录");
    }

    let _ = writeln!(table, "\n时间窗口 | 数量 | 首次错误 | 最后错误");
    let _ = writeln!(table, "--- | ---: | --- | ---");
    if trend.buckets.is_empty() {
        let _ = writeln!(table, "无时间窗口数据");
    } else {
        for bucket in &trend.buckets {
            let _ = writeln!(
                table,
                "[{}, {}) | {} | {} | {}",
                format_error_timeline_timestamp(bucket.bucket_start),
                format_error_timeline_timestamp(bucket.bucket_end),
                bucket.count,
                format_error_timeline_timestamp(bucket.first_timestamp),
                format_error_timeline_timestamp(bucket.last_timestamp)
            );
        }
    }

    let _ = writeln!(table, "\n错误排行");
    let _ = writeln!(table, "排名 | 级别 | 类型 | 数量 | 首次位置 | 消息");
    let _ = writeln!(table, "---: | --- | --- | ---: | --- | ---");
    if trend.top_errors.is_empty() {
        let _ = writeln!(table, "无匹配错误");
    } else {
        for error in &trend.top_errors {
            let _ = writeln!(
                table,
                "{} | {} | {} | {} | {}:{} | {}",
                error.rank,
                escape_text_table_cell(&error.levels.join("/")),
                escape_text_table_cell(&error.error_type),
                error.count,
                escape_text_table_cell(&error.first_source),
                error.first_line_number,
                escape_text_table_cell(&error.message)
            );
        }
    }

    if trend.untimestamped_records.is_empty() {
        let _ = writeln!(table, "\n无法解析时间戳的记录：无");
    } else {
        let _ = writeln!(table, "\n无法解析时间戳的记录");
        let _ = writeln!(table, "位置 | 原始时间戳 | 级别 | 日志内容");
        let _ = writeln!(table, "--- | --- | --- | ---");
        for record in &trend.untimestamped_records {
            let timestamp = record.original_timestamp.as_deref().unwrap_or("(缺失)");
            let _ = writeln!(
                table,
                "{}:{} | {} | {} | {}",
                escape_text_table_cell(&record.source),
                record.line_number,
                escape_text_table_cell(timestamp),
                escape_text_table_cell(&record.level),
                escape_text_table_cell(&record.raw)
            );
        }
    }

    table
}

fn escape_text_table_cell(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

fn parse_error_timeline_options(args: &[String]) -> Result<ErrorTimelineOptions, String> {
    let mut options = ErrorTimelineOptions {
        files: Vec::new(),
        window_seconds: parse_window_seconds("5m").expect("default error timeline window is valid"),
        source: None,
        service: None,
        level: None,
        from: None,
        to: None,
        format: None,
        output: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--window" | "--窗口" => {
                let value = next_value(args, &mut index, argument)?;
                options.window_seconds = parse_window_seconds(&value)
                    .map_err(|error| format!("选项 {argument} 无效：{error}"))?;
            }
            "--source" | "--file" | "--来源" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空来源"));
                }
                options.source = Some(value);
            }
            "--service" | "--服务" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空服务名"));
                }
                options.service = Some(value);
            }
            "--level" | "--级别" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(value);
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "--format" | "--格式" => {
                let value = next_value(args, &mut index, argument)?
                    .trim()
                    .to_ascii_lowercase();
                set_error_timeline_format(&mut options.format, &value)?;
            }
            "--json" => set_error_timeline_format(&mut options.format, "json")?,
            "--output" | "--输出" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空文件路径"));
                }
                options.output = Some(PathBuf::from(value));
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知错误时间线选项：{value}\n运行 `logloom error-timeline --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    Ok(options)
}

fn set_error_timeline_format(format: &mut Option<String>, value: &str) -> Result<(), String> {
    if !matches!(value, "json" | "markdown") {
        return Err("错误时间线格式必须是 json 或 markdown".to_string());
    }
    if format.as_deref().is_some_and(|existing| existing != value) {
        return Err("--json 与 --format 指定的输出格式冲突".to_string());
    }
    *format = Some(value.to_string());
    Ok(())
}

fn validate_error_timeline_output_path(
    output_path: &Path,
    input_files: &[String],
) -> Result<(), String> {
    let overwrites_input = input_files
        .iter()
        .filter(|path| path.as_str() != "-")
        .any(|path| same_path(output_path, Path::new(path)));
    if overwrites_input {
        return Err(format!(
            "错误时间线输出文件不能覆盖输入日志：{}",
            output_path.display()
        ));
    }
    Ok(())
}

fn render_error_timeline_markdown(
    timeline: &ErrorTimeline,
    filter: &ErrorTimelineFilter,
) -> String {
    let mut markdown = String::new();
    let _ = writeln!(markdown, "# 错误时间线\n");
    let _ = writeln!(markdown, "- 匹配错误：{}", timeline.matched_count);
    let _ = writeln!(markdown, "- 时间窗口：{} 秒", timeline.window_seconds);
    let _ = writeln!(markdown, "- 已分桶：{}", timeline.timestamped_count);
    let _ = writeln!(markdown, "- 无法分桶：{}", timeline.untimestamped_count);
    if let Some(peak) = timeline
        .buckets
        .iter()
        .rev()
        .max_by_key(|bucket| bucket.count)
    {
        let _ = writeln!(
            markdown,
            "- 错误峰值：[{}, {})（{} 条）",
            format_error_timeline_timestamp(peak.bucket_start),
            format_error_timeline_timestamp(peak.bucket_end),
            peak.count
        );
    }
    let source = filter
        .source
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "全部来源".to_string());
    let service = filter
        .service
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "全部服务".to_string());
    let level = filter
        .level
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "ERROR、FATAL、CRITICAL".to_string());
    let from = filter
        .from
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "不限".to_string());
    let to = filter
        .to
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "不限".to_string());
    let _ = writeln!(markdown, "- 来源：{source}");
    let _ = writeln!(markdown, "- 服务：{service}");
    let _ = writeln!(markdown, "- 级别：{level}");
    let _ = writeln!(markdown, "- 时间范围：{from} 至 {to}（包含边界）\n");

    if timeline.matched_count == 0 {
        markdown.push_str("没有匹配的 ERROR、FATAL 或 CRITICAL 日志。\n");
        return markdown;
    }
    for (index, bucket) in timeline.buckets.iter().enumerate() {
        let _ = writeln!(
            markdown,
            "## {}. 时间桶 [{}, {})（{} 条）\n",
            index + 1,
            format_error_timeline_timestamp(bucket.bucket_start),
            format_error_timeline_timestamp(bucket.bucket_end),
            bucket.count
        );
        markdown.push_str("| 时间戳（UTC） | 级别 | 来源 | 行号 | 原始日志 |\n");
        markdown.push_str("| --- | --- | --- | ---: | --- |\n");
        for record in &bucket.records {
            let timestamp = record
                .timestamp
                .map(format_error_timeline_timestamp)
                .unwrap_or_default();
            let _ = writeln!(
                markdown,
                "| {} | {} | {} | {} | {} |",
                timestamp,
                markdown_escape(&record.level),
                markdown_escape(&record.source),
                record.line_number,
                markdown_escape(&record.raw)
            );
        }
        markdown.push('\n');
    }

    if !timeline.untimestamped_records.is_empty() {
        let _ = writeln!(
            markdown,
            "## 无法分桶的错误（{} 条）\n",
            timeline.untimestamped_records.len()
        );
        markdown.push_str("| 级别 | 来源 | 行号 | 原始日志 |\n");
        markdown.push_str("| --- | --- | ---: | --- |\n");
        for record in &timeline.untimestamped_records {
            let _ = writeln!(
                markdown,
                "| {} | {} | {} | {} |",
                markdown_escape(&record.level),
                markdown_escape(&record.source),
                record.line_number,
                markdown_escape(&record.raw)
            );
        }
    }
    markdown
}

fn format_error_timeline_timestamp(timestamp: f64) -> String {
    let milliseconds = (timestamp * 1000.0).round();
    if !(-62_167_219_200_000.0..253_402_300_800_000.0).contains(&milliseconds) {
        return format!("{timestamp:.3} Unix 秒");
    }
    let milliseconds = milliseconds as i64;
    let seconds = milliseconds.div_euclid(1000);
    let seconds_in_day = seconds.rem_euclid(86_400);
    let shifted_days = seconds.div_euclid(86_400) + 719_468;
    let era = shifted_days.div_euclid(146_097);
    let day_of_era = shifted_days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = shifted_month + if shifted_month < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let hour = seconds_in_day / 3600;
    let minute = seconds_in_day % 3600 / 60;
    let second = seconds_in_day % 60;
    let fraction = milliseconds.rem_euclid(1000);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{fraction:03}Z")
}

fn print_error_timeline_help() {
    println!(
        "logloom error-timeline / 错误时间线 — 按固定时间窗口汇总 ERROR、FATAL 和 CRITICAL 日志\n\n用法：\n  logloom error-timeline <日志文件...> [选项]\n  logloom 错误时间线 <日志文件...> [选项]\n\n选项：\n  --window <时间>      时间窗口，默认 5m；按 Unix 时间对齐\n  --source <文件>      仅包含指定来源（兼容 --file、--来源）\n  --service <服务>     仅包含指定服务（兼容 --服务）\n  --level <级别>       仅包含指定错误级别（兼容 --级别）\n  --from <时间>        包含此时间及之后的日志\n  --to <时间>          包含此时间及之前的日志\n  --format <格式>      输出 json 或 markdown，默认 markdown\n  --json               --format json 的简写\n  --output <路径>      写入指定文件；省略时输出到标准输出\n  -h, --help           显示此帮助\n\n时间窗口示例：30s、5m、2h；时间边界支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。无有效时间戳的匹配记录会单独列出。\n\n示例：\n  logloom error-timeline ./api.log ./worker.log --window 5m\n  logloom 错误时间线 ./app.log --服务 api --from 2026-12-10 --json --输出 ./timeline.json"
    );
}

#[derive(Debug)]
struct ErrorTrendOptions {
    files: Vec<String>,
    window_seconds: u64,
    source: Option<String>,
    service: Option<String>,
    level: Option<String>,
    from: Option<String>,
    to: Option<String>,
    top: usize,
    format: Option<String>,
    output: Option<PathBuf>,
    help: bool,
}

const DEFAULT_ERROR_TREND_TOP: usize = 5;

#[derive(Debug)]
struct ErrorPeaksOptions {
    files: Vec<String>,
    granularity: ErrorPeakGranularity,
    from: Option<String>,
    to: Option<String>,
    help: bool,
}

fn parse_error_peaks_options(args: &[String]) -> Result<ErrorPeaksOptions, String> {
    let mut options = ErrorPeaksOptions {
        files: Vec::new(),
        granularity: ErrorPeakGranularity::OneMinute,
        from: None,
        to: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--granularity" | "--粒度" | "--window" | "--窗口" => {
                let value = next_value(args, &mut index, argument)?;
                options.granularity = match value.as_str() {
                    "1m" => ErrorPeakGranularity::OneMinute,
                    "5m" => ErrorPeakGranularity::FiveMinutes,
                    _ => {
                        return Err(format!(
                            "选项 {argument} 仅支持 1m 或 5m；运行 `logloom peaks --help` 查看用法"
                        ));
                    }
                };
            }
            "--from" | "--起始时间" | "--to" | "--结束时间" => {
                let value = next_value(args, &mut index, argument)?;
                if logloom::time_navigation::parse_timestamp(&value).is_none() {
                    return Err(format!(
                        "{argument} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
                    ));
                }
                if matches!(argument, "--from" | "--起始时间") {
                    options.from = Some(value);
                } else {
                    options.to = Some(value);
                }
            }
            "-" => {
                return Err(
                    "错误高峰仅支持显式提供的本地日志文件，不支持标准输入；运行 `logloom peaks --help` 查看用法"
                        .to_string(),
                );
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知错误高峰选项：{value}\n运行 `logloom peaks --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    Ok(options)
}

fn print_error_peaks_help() {
    println!(
        "logloom peaks / 错误高峰 — 按分钟或五分钟统计错误高峰\n\n用法：\n  logloom peaks <日志文件...> [选项]\n  logloom 错误高峰 <日志文件...> [选项]\n\n选项：\n  --granularity、--window <粒度>  统计窗口：1m 或 5m，默认 1m（兼容 --粒度、--窗口）\n  --from、--起始时间 <时间>       包含此时间及之后的错误\n  --to、--结束时间 <时间>         包含此时间及之前的错误\n  -h、--help                     显示此帮助\n\n窗口按 UTC 固定边界对齐。仅读取显式提供的本地文件，仅统计解析出的 ERROR、FATAL 和 CRITICAL；有效时间错误按包含边界筛选，缺少或无效时间戳的错误始终单独计数，不受时间范围影响。每个时间桶显示代表原始日志及可复制的 logloom context 命令。时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。\n\n示例：\n  logloom peaks ./api.jsonl ./worker.jsonl\n  logloom peaks --window 5m ./api.jsonl --from 2026-12-23T10:00:00Z --to 2026-12-23T11:00:00Z"
    );
}

fn parse_error_trend_options(args: &[String]) -> Result<ErrorTrendOptions, String> {
    let mut options = ErrorTrendOptions {
        files: Vec::new(),
        window_seconds: parse_window_seconds("5m").expect("default error trend window is valid"),
        source: None,
        service: None,
        level: None,
        from: None,
        to: None,
        top: DEFAULT_ERROR_TREND_TOP,
        format: None,
        output: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--window" | "--窗口" => {
                let value = next_value(args, &mut index, argument)?;
                options.window_seconds = parse_window_seconds(&value)
                    .map_err(|error| format!("选项 {argument} 无效：{error}"))?;
            }
            "--source" | "--file" | "--来源" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空来源"));
                }
                options.source = Some(value);
            }
            "--service" | "--服务" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空服务名"));
                }
                options.service = Some(value);
            }
            "--level" | "--级别" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(value);
            }
            "--top" | "--前" => {
                let value = next_value(args, &mut index, argument)?;
                let count = value
                    .parse::<usize>()
                    .ok()
                    .filter(|count| *count > 0)
                    .ok_or_else(|| format!("选项 {argument} 需要大于 0 的整数"))?;
                options.top = count;
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "--format" | "--格式" => {
                let value = next_value(args, &mut index, argument)?
                    .trim()
                    .to_ascii_lowercase();
                set_error_trend_format(&mut options.format, &value)?;
            }
            "--json" => set_error_trend_format(&mut options.format, "json")?,
            "--output" | "--输出" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空文件路径"));
                }
                options.output = Some(PathBuf::from(value));
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知错误趋势选项：{value}\n运行 `logloom error-trend --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    Ok(options)
}

fn set_error_trend_format(format: &mut Option<String>, value: &str) -> Result<(), String> {
    if !matches!(value, "json" | "table") {
        return Err("错误趋势格式必须是 json 或 table".to_string());
    }
    if format.as_deref().is_some_and(|existing| existing != value) {
        return Err("--json 与 --format 指定的输出格式冲突".to_string());
    }
    *format = Some(value.to_string());
    Ok(())
}

fn validate_error_trend_output_path(
    output_path: &Path,
    input_files: &[String],
) -> Result<(), String> {
    let overwrites_input = input_files
        .iter()
        .filter(|path| path.as_str() != "-")
        .any(|path| same_path(output_path, Path::new(path)));
    if overwrites_input {
        return Err(format!(
            "错误趋势输出文件不能覆盖输入日志：{}",
            output_path.display()
        ));
    }
    Ok(())
}

fn print_error_trend_help() {
    println!(
        "logloom error-trend / 错误趋势 — 按固定时间窗口统计错误数量变化\n\n用法：\n  logloom error-trend <日志文件...> [选项]\n  logloom 错误趋势 <日志文件...> [选项]\n\n选项：\n  --window <时间>      时间窗口，默认 5m\n  --source <文件>      仅统计指定来源（兼容 --file、--来源）\n  --service <服务>     仅统计指定服务（兼容 --服务）\n  --level <级别>       仅统计指定错误级别（兼容 --级别）\n  --from <时间>        包含此时间及之后的日志\n  --to <时间>          包含此时间及之前的日志\n  --top <数量>         最多列出指定数量的错误类型和消息，默认 {DEFAULT_ERROR_TREND_TOP}\n  --format <格式>      输出 table 或 json，默认 table\n  --json               输出 JSON\n  --output <路径>      写入指定文件；省略时输出到标准输出\n  -h, --help           显示此帮助\n\n时间窗口示例：30s、5m、2h；时间边界支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。\n\n示例：\n  logloom error-trend ./api.log ./worker.log --window 5m --top 10\n  logloom 错误趋势 ./app.log --级别 FATAL --from 2026-12-10 --json"
    );
}

#[derive(Debug)]
struct EventTimelineOptions {
    files: Vec<String>,
    window_seconds: u64,
    level: Option<String>,
    query: String,
    from: Option<String>,
    to: Option<String>,
    format: Option<String>,
    output: Option<PathBuf>,
    help: bool,
}

fn run_event_timeline(args: &[String]) -> Result<(), String> {
    let options = parse_event_timeline_options(args)?;
    if options.help {
        print_event_timeline_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "事件时间线至少需要一个日志文件；运行 `logloom event-timeline --help` 查看用法"
                .to_string(),
        );
    }
    let bookmarks =
        BookmarkStore::open_default().map_err(|error| format!("读取默认书签文件失败：{error}"))?;
    if let Some(output_path) = options.output.as_deref() {
        validate_event_timeline_output_path(output_path, &options.files, bookmarks.path())?;
    }

    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let filter = EventTimelineFilter {
        window_seconds: options.window_seconds,
        query: options.query,
        level: options.level,
        from: options.from,
        to: options.to,
    };
    let timeline = build_event_timeline(&store.entries, bookmarks.all(), &filter)
        .map_err(|error| format!("生成事件时间线失败：{error}"))?;
    let mut rendered = match options.format.as_deref().unwrap_or("markdown") {
        "json" => serde_json::to_string_pretty(&timeline)
            .map_err(|error| format!("序列化事件时间线失败：{error}"))?,
        "markdown" => render_event_timeline_markdown(&timeline),
        _ => unreachable!("event-timeline parser validates --format"),
    };
    if !rendered.ends_with('\n') {
        rendered.push('\n');
    }

    if let Some(output) = options.output {
        std::fs::write(&output, rendered)
            .map_err(|error| format!("写入事件时间线文件 {} 失败：{error}", output.display()))?;
        println!("事件时间线已输出到 {}", output.display());
    } else {
        print!("{rendered}");
    }
    Ok(())
}

fn parse_event_timeline_options(args: &[String]) -> Result<EventTimelineOptions, String> {
    let mut options = EventTimelineOptions {
        files: Vec::new(),
        window_seconds: parse_window_seconds("5m").expect("default event timeline window is valid"),
        level: None,
        query: String::new(),
        from: None,
        to: None,
        format: None,
        output: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--window" | "--窗口" => {
                let value = next_value(args, &mut index, argument)?;
                options.window_seconds = parse_window_seconds(&value)
                    .map_err(|error| format!("选项 {argument} 无效：{error}"))?;
            }
            "--level" | "--级别" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(value);
            }
            "--query" | "--关键词" | "-q" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空关键词"));
                }
                options.query = value;
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "--format" => {
                let value = next_value(args, &mut index, argument)?.to_ascii_lowercase();
                set_event_timeline_format(&mut options.format, &value)?;
            }
            "--json" => set_event_timeline_format(&mut options.format, "json")?,
            "--output" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err("选项 --output 需要非空文件路径".to_string());
                }
                options.output = Some(PathBuf::from(value));
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知事件时间线选项：{value}\n运行 `logloom event-timeline --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    Ok(options)
}

fn set_event_timeline_format(format: &mut Option<String>, value: &str) -> Result<(), String> {
    if !matches!(value, "json" | "markdown") {
        return Err("事件时间线格式必须是 json 或 markdown".to_string());
    }
    if format.as_deref().is_some_and(|existing| existing != value) {
        return Err("--json 与 --format 指定的输出格式冲突".to_string());
    }
    *format = Some(value.to_string());
    Ok(())
}

fn validate_event_timeline_output_path(
    output_path: &Path,
    input_files: &[String],
    bookmarks_path: Option<&Path>,
) -> Result<(), String> {
    let overwrites_input = input_files
        .iter()
        .filter(|path| path.as_str() != "-")
        .any(|path| same_path(output_path, Path::new(path)));
    let overwrites_bookmarks = bookmarks_path.is_some_and(|path| same_path(output_path, path));
    if overwrites_input || overwrites_bookmarks {
        return Err(format!(
            "事件时间线输出文件不能覆盖输入日志或书签文件：{}",
            output_path.display()
        ));
    }
    Ok(())
}

fn print_event_timeline_help() {
    println!(
        "logloom event-timeline / 事件时间线 — 按时间窗口汇总匹配日志事件\n\n用法：\n  logloom event-timeline <日志文件...> [选项]\n  logloom 事件时间线 <日志文件...> [选项]\n\n选项：\n  --window <时间>      时间窗口，默认 5m；支持秒、分钟和小时\n  --level <级别>       仅包含指定日志级别\n  --query <关键词>     按日志内容筛选（兼容 --关键词、-q）\n  --from <时间>        包含此时间及之后的日志\n  --to <时间>          包含此时间及之前的日志\n  --format <格式>      输出 json 或 markdown，默认 markdown\n  --json               --format json 的简写\n  --output <路径>      写入指定文件；省略时输出到标准输出\n  -h, --help           显示此帮助\n\n时间窗口示例：30s、5m、2h；时间边界支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。收藏标记从默认书签文件（LOGLOOM_BOOKMARKS）读取。\n\n示例：\n  logloom event-timeline ./api.log ./worker.log --window 5m --level ERROR\n  logloom 事件时间线 ./app.log --关键词 '连接失败' --json --output ./timeline.json"
    );
}

#[derive(Debug)]
struct IncidentBriefOptions {
    files: Vec<String>,
    query: String,
    level: Option<String>,
    from: Option<String>,
    to: Option<String>,
    source: Option<String>,
    field: Option<String>,
    value: Option<String>,
    output: Option<PathBuf>,
    help: bool,
}

fn run_incident_brief(args: &[String]) -> Result<(), String> {
    let options = parse_incident_brief_options(args)?;
    if options.help {
        print_incident_brief_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "事件摘要至少需要一个日志文件；运行 `logloom incident-brief --help` 查看用法"
                .to_string(),
        );
    }
    if let Some(output_path) = options
        .output
        .as_deref()
        .filter(|path| *path != Path::new("-"))
    {
        validate_incident_brief_output_path(output_path, &options.files)?;
    }

    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let filter = SearchFilter {
        query: options.query,
        level: options.level,
        from: options.from,
        to: options.to,
        source: options.source,
        field: options.field,
        value: options.value,
    };
    let ids = store.search(&filter);
    let rendered = logloom::incident_brief::render_incident_brief(&store.entries, &ids);
    match options.output.as_deref() {
        Some(output_path) if output_path != Path::new("-") => {
            fs::write(output_path, rendered).map_err(|error| {
                format!("写入事件摘要文件 {} 失败：{error}", output_path.display())
            })?;
            println!("事件摘要已输出到 {}", output_path.display());
        }
        _ => {
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(rendered.as_bytes())
                .map_err(|error| format!("写入标准输出失败：{error}"))?;
        }
    }
    Ok(())
}

fn parse_incident_brief_options(args: &[String]) -> Result<IncidentBriefOptions, String> {
    let mut options = IncidentBriefOptions {
        files: Vec::new(),
        query: String::new(),
        level: None,
        from: None,
        to: None,
        source: None,
        field: None,
        value: None,
        output: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--query" | "--关键词" | "-q" => {
                let query = next_value(args, &mut index, argument)?;
                if query.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空关键词"));
                }
                options.query = query;
            }
            "--level" | "--级别" => {
                let level = next_value(args, &mut index, argument)?;
                if level.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(level);
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "--source" => {
                let source = next_value(args, &mut index, argument)?;
                if source.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空来源"));
                }
                options.source = Some(source);
            }
            "--field" => {
                let field = next_value(args, &mut index, argument)?;
                if field.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空字段名"));
                }
                options.field = Some(field);
            }
            "--value" => options.value = Some(next_value(args, &mut index, argument)?),
            "--output" | "--输出" => {
                options.output = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知事件摘要选项：{value}\n运行 `logloom incident-brief --help` 查看用法"
                ));
            }
            path => options.files.push(path.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    if options.value.is_some() && options.field.is_none() {
        return Err("选项 --value 需要同时指定 --field".to_string());
    }
    if options
        .output
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err("--output 需要非空文件路径".to_string());
    }
    Ok(options)
}

fn validate_incident_brief_output_path(output_path: &Path, files: &[String]) -> Result<(), String> {
    if files
        .iter()
        .filter(|path| path.as_str() != "-")
        .any(|path| same_path(output_path, Path::new(path)))
    {
        return Err(format!(
            "事件摘要输出不能覆盖输入日志文件：{}",
            output_path.display()
        ));
    }
    Ok(())
}

fn print_incident_brief_help() {
    println!(
        "logloom incident-brief / 事件摘要 — 根据筛选条件生成事件摘要\n\n用法：\n  logloom incident-brief <日志文件...> [选项]\n  logloom 事件摘要 <日志文件...> [选项]\n\n选项：\n  --query <关键词>     按日志内容筛选（兼容 --关键词、-q）\n  --level <级别>       按日志级别筛选（兼容 --级别）\n  --from <时间>        包含此时间及之后的日志（兼容 --起始时间）\n  --to <时间>          包含此时间及之前的日志（兼容 --结束时间）\n  --source <来源>      仅筛选指定日志来源\n  --field <字段>       要求日志包含指定字段\n  --value <值>         筛选字段值包含的文本，需同时指定 --field\n  --output <路径>      写入文件；省略或指定 - 时输出到标准输出（兼容 --输出）\n  -h, --help           显示此帮助\n\n时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。可指定多个日志文件，使用 - 从标准输入读取。\n\n示例：\n  logloom incident-brief ./api.log ./worker.log --level ERROR --query '连接超时'\n  logloom 事件摘要 ./app.log --起始时间 2026-12-01 --输出 ./incident.md"
    );
}

fn print_request_trail(trail: &logloom::request_trail::RequestTrail) {
    println!("请求编号：{}", trail.request_id);
    if trail.events.is_empty() && trail.undated_events.is_empty() {
        println!("没有找到匹配日志");
        return;
    }
    println!(
        "可识别时间的事件（{} 条，按时间排列）：",
        trail.events.len()
    );
    if trail.events.is_empty() {
        println!("  没有找到可识别时间的匹配记录");
    }
    for event in &trail.events {
        let service = event
            .service()
            .map(|value| format!(" 服务={value}"))
            .unwrap_or_default();
        let level = event
            .level
            .as_deref()
            .map(|value| format!(" [{value}]"))
            .unwrap_or_default();
        let interval = event
            .interval_seconds
            .map(|seconds| format!("（距上一事件 {:.3} 秒）", seconds))
            .unwrap_or_default();
        println!(
            "- {} {}:{}{service}{level}{interval}",
            event.timestamp.as_deref().unwrap_or("时间未知"),
            event.source,
            event.line_number
        );
        println!("  {}", event.raw);
    }
    if !trail.undated_events.is_empty() {
        println!(
            "无可识别时间的记录（{} 条，不参与时间排序）：",
            trail.undated_events.len()
        );
        for event in &trail.undated_events {
            let service = event
                .service()
                .map(|value| format!(" 服务={value}"))
                .unwrap_or_default();
            let level = event
                .level
                .as_deref()
                .map(|value| format!(" [{value}]"))
                .unwrap_or_default();
            println!("- {}:{}{service}{level}", event.source, event.line_number);
            println!("  {}", event.raw);
        }
    }
}

fn print_request_trail_help() {
    println!("{}", concat!(
        "logloom request-trail / request-timeline — 汇总一次请求散落在多个日志文件中的完整经过\n\n",
        "别名：trail、timeline、请求轨迹、请求时间线\n\n",
        "用法：\n",
        "  logloom request-trail <编号> <日志文件...> [选项]\n",
        "  logloom request-timeline <编号> <日志文件...> [选项]\n\n",
        "选项：\n",
        "  --field <字段>              按指定 JSON 或文本字段精确匹配编号\n",
        "  --kind <request_id|trace_id> 精确指定标识类型，避免同值混淆\n",
        "  --pattern <正则>             使用自定义文本规则提取编号，优先取第一个捕获组\n",
        "  --json                       以 JSON 输出事件及来源行号\n",
        "  -h, --help                   显示此帮助\n\n",
        "--field、--kind 和 --pattern 用于选择编号匹配方式，不能组合使用。默认识别 JSON 的 request_id、trace_id 字段，以及文本中的 request_id=、trace_id=、request=、trace= 等常见键值写法。可识别时间的事件按时间排列并显示相邻间隔；记录会显示服务、级别、来源行号和原始日志；无时间记录单独列出，不计算耗时。\n\n",
        "示例：\n",
        "  logloom request-trail req-42 ./app.log ./worker.log\n",
        "  logloom request-trail req-42 ./app.jsonl --field context.requestId\n",
        "  logloom request-timeline trace-17 ./api.log ./jobs.log --kind trace_id\n",
        "  logloom trail trace-17 ./api.log ./jobs.log --pattern 'trace[=: ]+([A-Za-z0-9-]+)'\n",
        "  logloom 请求时间线 req-42 ./app.jsonl ./worker.jsonl --json"
    ));
}

fn run_saved_searches(args: &[String]) -> Result<(), String> {
    let Some(action) = args.first().map(String::as_str) else {
        print_saved_search_help();
        return Ok(());
    };
    if matches!(action, "-h" | "--help") {
        print_saved_search_help();
        return Ok(());
    }

    let options = parse_saved_search_options(&args[1..])?;
    if options.help {
        print_saved_search_help();
        return Ok(());
    }

    let path = options.store_path.clone().unwrap_or_else(|| {
        std::env::var_os("LOGLOOM_SAVED_SEARCHES")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(logloom::saved_searches::DEFAULT_SAVED_SEARCHES_FILE))
    });
    let mut searches = SavedSearchStore::open(&path)
        .map_err(|error| format!("读取已保存搜索文件 {} 失败：{error}", path.display()))?;

    match action {
        "list" | "列表" => {
            if !options.positional.is_empty() || options.has_filters() {
                return Err("列表命令不接受额外参数".to_string());
            }
            if options.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(searches.all())
                        .map_err(|error| format!("序列化已保存搜索失败：{error}"))?
                );
            } else {
                print_saved_searches(searches.all());
            }
        }
        "save" | "create" | "保存" | "创建" => {
            if options.json {
                return Err("保存命令不支持 --json".to_string());
            }
            if options.positional.len() != 1 {
                return Err("保存命令需要且只接受一个搜索名称".to_string());
            }
            let name = &options.positional[0];
            let filter = SearchFilter {
                query: options.query.unwrap_or_default(),
                level: options.level,
                source: options.source,
                from: options.from,
                to: options.to,
                field: options.field,
                value: options.value,
            };
            let saved = searches
                .create_from_filter(name, &filter)
                .map_err(|error| format!("保存搜索失败：{error}"))?;
            println!("已保存搜索“{}” [ID: {}]", saved.name, saved.id);
            print_saved_search_conditions(&saved);
        }
        "rename" | "重命名" => {
            if options.json {
                return Err("重命名命令不支持 --json".to_string());
            }
            if options.has_filters() {
                return Err("重命名命令不接受筛选条件".to_string());
            }
            let reference = options
                .positional
                .first()
                .ok_or_else(|| "重命名命令需要搜索名称或 ID".to_string())?;
            let name = options
                .positional
                .get(1)
                .ok_or_else(|| "重命名命令需要新的搜索名称".to_string())?;
            if options.positional.len() != 2 {
                return Err("重命名命令需要搜索名称或 ID，以及新的搜索名称".to_string());
            }
            let id = searches
                .find_name_or_id(reference)
                .map(|search| search.id.clone())
                .ok_or_else(|| format!("找不到已保存搜索：{reference}"))?;
            let saved = searches
                .rename(&id, name)
                .map_err(|error| format!("重命名搜索失败：{error}"))?
                .ok_or_else(|| format!("找不到已保存搜索：{reference}"))?;
            println!("已将搜索重命名为“{}” [ID: {}]", saved.name, saved.id);
            print_saved_search_conditions(&saved);
        }
        "delete" | "remove" | "删除" => {
            if options.json {
                return Err("删除命令不支持 --json".to_string());
            }
            if options.has_filters() {
                return Err("删除命令不接受筛选条件".to_string());
            }
            if options.positional.len() != 1 {
                return Err("删除命令需要一个搜索名称或 ID".to_string());
            }
            let reference = &options.positional[0];
            let id = searches
                .find_name_or_id(reference)
                .map(|search| search.id.clone())
                .ok_or_else(|| format!("找不到已保存搜索：{reference}"))?;
            searches
                .remove(&id)
                .map_err(|error| format!("删除搜索失败：{error}"))?;
            println!("已删除搜索“{reference}” [ID: {id}]");
        }
        "run" | "execute" | "执行" | "重跑" | "运行" => {
            if options.json {
                return Err("执行命令不支持 --json".to_string());
            }
            if options.has_filters() {
                return Err("执行命令不接受筛选条件".to_string());
            }
            let reference = options
                .positional
                .first()
                .ok_or_else(|| "执行命令需要搜索名称或 ID".to_string())?;
            let saved = searches
                .find_name_or_id(reference)
                .ok_or_else(|| format!("找不到已保存搜索：{reference}"))?;
            let files = &options.positional[1..];
            println!("执行已保存搜索“{}” [ID: {}]", saved.name, saved.id);
            print_saved_search_conditions(saved);
            let entries = run_saved_search(saved, files)?;
            println!("搜索“{}”命中 {} 条日志", saved.name, entries.len());
            for entry in entries {
                let level = entry
                    .level
                    .as_deref()
                    .map(|value| format!(" [{value}]"))
                    .unwrap_or_default();
                println!(
                    "{}:{}:{level} {}",
                    entry.source, entry.line_number, entry.raw
                );
            }
        }
        _ => return Err("请指定 list、save、rename、delete 或 run 子命令".to_string()),
    }
    Ok(())
}

#[derive(Debug, Default)]
struct SavedSearchOptions {
    store_path: Option<PathBuf>,
    json: bool,
    help: bool,
    query: Option<String>,
    level: Option<String>,
    source: Option<String>,
    from: Option<String>,
    to: Option<String>,
    field: Option<String>,
    value: Option<String>,
    positional: Vec<String>,
}

impl SavedSearchOptions {
    fn has_filters(&self) -> bool {
        self.query.is_some()
            || self.level.is_some()
            || self.source.is_some()
            || self.from.is_some()
            || self.to.is_some()
            || self.field.is_some()
            || self.value.is_some()
    }
}

fn parse_saved_search_options(args: &[String]) -> Result<SavedSearchOptions, String> {
    let mut options = SavedSearchOptions::default();
    let mut index = 0;
    while index < args.len() {
        let option = args[index].as_str();
        let value = match option {
            "--store" | "--存储" => {
                index += 1;
                options.store_path = Some(PathBuf::from(saved_search_option_value(
                    args, index, option,
                )?));
                None
            }
            "--query" | "--关键词" | "-q" => {
                index += 1;
                options.query = Some(saved_search_option_value(args, index, option)?.to_string());
                None
            }
            "--level" | "--级别" => {
                index += 1;
                options.level = Some(saved_search_option_value(args, index, option)?.to_string());
                None
            }
            "--source" | "--来源" => {
                index += 1;
                options.source = Some(saved_search_option_value(args, index, option)?.to_string());
                None
            }
            "--from" | "--起始时间" => {
                index += 1;
                options.from = Some(saved_search_option_value(args, index, option)?.to_string());
                None
            }
            "--to" | "--结束时间" => {
                index += 1;
                options.to = Some(saved_search_option_value(args, index, option)?.to_string());
                None
            }
            "--field" | "--字段" => {
                index += 1;
                options.field = Some(saved_search_option_value(args, index, option)?.to_string());
                None
            }
            "--value" | "--字段值" => {
                index += 1;
                options.value = Some(saved_search_option_value(args, index, option)?.to_string());
                None
            }
            "--json" => {
                options.json = true;
                None
            }
            "-h" | "--help" => {
                options.help = true;
                None
            }
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知已保存搜索选项：{value}\n运行 `logloom saved-searches --help` 查看用法"
                ));
            }
            value => Some(value.to_string()),
        };
        if let Some(value) = value {
            options.positional.push(value);
        }
        index += 1;
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    if options.value.is_some()
        && !options
            .field
            .as_deref()
            .is_some_and(|field| !field.trim().is_empty())
    {
        return Err("选项 --value 需要同时指定非空的 --field".to_string());
    }
    Ok(options)
}

fn saved_search_option_value<'a>(
    args: &'a [String],
    index: usize,
    option: &str,
) -> Result<&'a str, String> {
    args.get(index)
        .map(String::as_str)
        .ok_or_else(|| format!("选项 {option} 需要一个值"))
}

fn run_saved_search(
    saved: &SavedSearch,
    files: &[String],
) -> Result<Vec<logloom::LogEntry>, String> {
    let paths = if let Some(source) = saved.source.as_deref() {
        if !files.is_empty() && !files.iter().any(|file| file == source) {
            return Err(format!(
                "搜索“{}”限定文件为 {source}，执行时无需传文件；或传入该文件路径",
                saved.name
            ));
        }
        vec![source.to_string()]
    } else if files.is_empty() {
        return Err(format!(
            "搜索“{}”未限定文件，请在名称后指定一个或多个日志文件",
            saved.name
        ));
    } else {
        files.to_vec()
    };

    let mut store = LogStore::new();
    for path in paths {
        store
            .load_path(std::path::Path::new(&path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }
    Ok(saved
        .matching_ids(&store)
        .into_iter()
        .filter_map(|id| store.entries.get(id).cloned())
        .collect())
}

fn print_saved_searches(searches: &[SavedSearch]) {
    if searches.is_empty() {
        println!("没有已保存的搜索");
        return;
    }
    println!("已保存搜索（{} 条）", searches.len());
    for search in searches {
        println!("- {} [ID: {}]", search.name, search.id);
        print_saved_search_conditions(search);
    }
}

fn print_saved_search_conditions(search: &SavedSearch) {
    println!(
        "  关键词：{}",
        if search.query.is_empty() {
            "不限".to_string()
        } else {
            search.query.clone()
        }
    );
    println!("  级别：{}", search.level.as_deref().unwrap_or("全部级别"));
    println!(
        "  文件范围：{}",
        search.source.as_deref().unwrap_or("全部文件")
    );
    if let Some(from) = search.from.as_deref() {
        println!("  起始时间：{from}");
    }
    if let Some(to) = search.to.as_deref() {
        println!("  结束时间：{to}");
    }
    if let Some(field) = search.field.as_deref() {
        println!("  字段：{field}");
    }
    if let Some(value) = search.value.as_deref() {
        println!("  字段值：{value}");
    }
}

fn print_saved_search_help() {
    println!(
        "logloom saved-searches — 管理和重跑已保存搜索\n\n用法：\n  logloom saved-searches list [--json] [--store <文件>]\n  logloom saved-searches save <名称> [筛选选项] [--store <文件>]\n  logloom saved-searches rename <名称或 ID> <新名称> [--store <文件>]\n  logloom saved-searches delete <名称或 ID> [--store <文件>]\n  logloom saved-searches run <名称或 ID> [日志文件...] [--store <文件>]\n\n筛选选项：\n  --query <关键词>    匹配日志原文或消息（兼容 -q、--关键词）\n  --level <级别>      按 DEBUG、INFO、WARN、ERROR 等级筛选（兼容 --级别）\n  --source <文件>     仅筛选指定来源（兼容 --来源）\n  --from <时间>       筛选此时间及之后的日志（兼容 --起始时间）\n  --to <时间>         筛选此时间及之前的日志（兼容 --结束时间）\n  --field <字段>      要求日志包含指定字段（兼容 --字段）\n  --value <值>        筛选字段值包含的文本，需同时指定 --field（兼容 --字段值）\n  --store <文件>      指定已保存搜索文件（兼容 --存储）\n  -h, --help          显示此帮助\n\n操作也支持中文别名：列表、保存、重命名、删除、重跑。save 会记录关键词、级别、来源、时间范围和字段条件，未设置的条件不参与筛选。时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳，--from 不能晚于 --to。rename 与 delete 可通过名称或 ID 指定搜索。run 会展示保存时的实际条件并执行筛选。指定了来源的搜索会自动读取该日志文件；未指定来源时，需在名称后提供一个或多个日志文件。结果包含文件和行号，可用 logloom context --file <文件> --line <行号> 展开上下文。\n\n搜索文件默认是当前目录下的 .logloom-saved-searches.json，也可通过 LOGLOOM_SAVED_SEARCHES 环境变量或 --store 指定。\n\n示例：\n  logloom saved-searches list\n  logloom saved-searches save '数据库连接错误' --query '连接失败' --level ERROR --source ./app.log\n  logloom saved-searches save '近期管理员登录' --from 2026-12-01 --field user --value admin\n  logloom saved-searches rename '数据库连接错误' '数据库连接故障'\n  logloom saved-searches run '数据库连接故障'\n  logloom saved-searches run 1 --store ./searches.json\n  logloom saved-searches delete 1"
    );
}

#[derive(Default)]
struct ContextOptions {
    file: Option<PathBuf>,
    line: Option<usize>,
    before: usize,
    after: usize,
    help: bool,
}

fn run_context(args: &[String]) -> Result<(), String> {
    let options = parse_context_options(args)?;
    if options.help {
        print_context_help();
        return Ok(());
    }

    let path = options
        .file
        .ok_or_else(|| "上下文命令需要 --file 指定日志文件".to_string())?;
    let line_number = options
        .line
        .ok_or_else(|| "上下文命令需要 --line 指定目标行号".to_string())?;
    if line_number == 0 {
        return Err("行号从 1 开始".to_string());
    }

    let mut store = LogStore::new();
    store
        .load_path(&path)
        .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
    let source = path.display().to_string();
    let context = context_for_line(&store, &source, line_number, options.before, options.after)
        .ok_or_else(|| format!("文件 {} 中不存在第 {line_number} 行", path.display()))?;

    for entry in context {
        let marker = if entry.line_number == line_number {
            ">"
        } else {
            " "
        };
        println!(
            "{}:{}: {marker} {}",
            entry.source, entry.line_number, entry.raw
        );
    }
    Ok(())
}

fn parse_context_options(args: &[String]) -> Result<ContextOptions, String> {
    let mut options = ContextOptions {
        before: 10,
        after: 10,
        ..ContextOptions::default()
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--file" | "--文件" => {
                options.file = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            "--line" | "--行号" => {
                options.line = Some(parse_context_count(
                    &next_value(args, &mut index, argument)?,
                    argument,
                )?);
            }
            "--before" | "--前" => {
                options.before =
                    parse_context_count(&next_value(args, &mut index, argument)?, argument)?;
            }
            "--after" | "--后" => {
                options.after =
                    parse_context_count(&next_value(args, &mut index, argument)?, argument)?;
            }
            _ => {
                return Err(format!(
                    "未知上下文选项：{argument}\n运行 `logloom context --help` 查看用法"
                ));
            }
        }
        index += 1;
    }
    Ok(options)
}

fn parse_context_count(value: &str, option: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .map_err(|_| format!("选项 {option} 需要非负整数，收到：{value}"))
}

fn print_context_help() {
    println!(
        "logloom context — 查看指定日志行的前后上下文\n\n用法：\n  logloom context --file <文件> --line <行号> [选项]\n\n选项：\n  --file <文件>      指定日志文件（兼容 --文件）\n  --line <行号>      指定目标行，从 1 开始（兼容 --行号）\n  --before <数量>    显示目标行之前的行数，默认 10（兼容 --前）\n  --after <数量>     显示目标行之后的行数，默认 10（兼容 --后）\n  -h, --help         显示此帮助\n\n示例：\n  logloom context --file ./app.log --line 42 --before 10 --after 10"
    );
}

#[derive(Debug, Default)]
struct ErrorContextOptions {
    files: Vec<String>,
    before: usize,
    after: usize,
    query: String,
    output: Option<PathBuf>,
    help: bool,
}

fn run_error_context(args: &[String]) -> Result<(), String> {
    let options = parse_error_context_options(args)?;
    if options.help {
        print_error_context_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "错误上下文至少需要一个日志文件；运行 `logloom error-context --help` 查看用法"
                .to_string(),
        );
    }
    if let Some(output_path) = options.output.as_deref() {
        validate_error_context_output_path(output_path, &options.files)?;
    }

    let mut store = LogStore::new();
    let mut loaded_paths = HashSet::new();
    let mut stdin_loaded = false;
    let stdin_source = unique_error_context_stdin_source(&options.files);
    for source in &options.files {
        if source == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), stdin_source.clone())
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        let path = Path::new(source);
        let canonical_path = fs::canonicalize(path)
            .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
        if loaded_paths.insert(canonical_path) {
            store
                .load_path(path)
                .map_err(|error| format!("读取日志文件 {} 失败：{error}", path.display()))?;
        }
    }

    let matched_ids = error_context_matches(&store, &options.query)
        .into_iter()
        .collect::<HashSet<_>>();
    let mut rendered = String::new();
    if matched_ids.is_empty() {
        writeln!(
            rendered,
            "没有找到符合条件的 ERROR、FATAL 或 CRITICAL 日志。"
        )
        .expect("writing to a String cannot fail");
    } else {
        let mut displayed_ids = HashSet::new();
        for id in &matched_ids {
            displayed_ids.extend(
                store
                    .context(*id, options.before, options.after)
                    .into_iter()
                    .map(|entry| entry.id),
            );
        }

        writeln!(rendered, "错误上下文（{} 条命中）：", matched_ids.len())
            .expect("writing to a String cannot fail");
        for entry in &store.entries {
            if displayed_ids.contains(&entry.id) {
                let marker = if matched_ids.contains(&entry.id) {
                    ">"
                } else {
                    " "
                };
                writeln!(
                    rendered,
                    "{}:{}: {marker} {}",
                    entry.source, entry.line_number, entry.raw
                )
                .expect("writing to a String cannot fail");
            }
        }
    }

    if let Some(output_path) = options.output {
        if output_path == Path::new("-") {
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(rendered.as_bytes())
                .map_err(|error| format!("写入标准输出失败：{error}"))?;
        } else {
            fs::write(&output_path, rendered).map_err(|error| {
                format!(
                    "写入错误上下文导出文件 {} 失败：{error}",
                    output_path.display()
                )
            })?;
            println!("错误上下文已导出：{}", output_path.display());
        }
    } else {
        print!("{rendered}");
    }
    Ok(())
}

fn validate_error_context_output_path(output_path: &Path, files: &[String]) -> Result<(), String> {
    if output_path == Path::new("-") {
        return Ok(());
    }
    if files
        .iter()
        .filter(|path| path.as_str() != "-")
        .any(|path| same_path(output_path, Path::new(path)))
    {
        return Err(format!(
            "错误上下文导出文件不能覆盖输入日志文件：{}",
            output_path.display()
        ));
    }
    Ok(())
}

fn unique_error_context_stdin_source(paths: &[String]) -> String {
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

fn error_context_matches(store: &LogStore, query: &str) -> Vec<usize> {
    store
        .search(&SearchFilter {
            query: query.to_string(),
            ..SearchFilter::default()
        })
        .into_iter()
        .filter(|id| {
            store
                .entries
                .get(*id)
                .and_then(|entry| entry.level.as_deref())
                .is_some_and(|level| {
                    ["ERROR", "FATAL", "CRITICAL"]
                        .iter()
                        .any(|error_level| level.eq_ignore_ascii_case(error_level))
                })
        })
        .collect()
}

fn parse_error_context_options(args: &[String]) -> Result<ErrorContextOptions, String> {
    let mut options = ErrorContextOptions {
        before: 3,
        after: 3,
        ..ErrorContextOptions::default()
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--before" | "--前" => {
                options.before =
                    parse_context_count(&next_value(args, &mut index, argument)?, argument)?;
            }
            "--after" | "--后" => {
                options.after =
                    parse_context_count(&next_value(args, &mut index, argument)?, argument)?;
            }
            "--query" | "-q" | "--关键词" => {
                options.query = next_value(args, &mut index, argument)?;
                if options.query.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空关键词"));
                }
            }
            "--output" | "-o" | "--输出" => {
                let value = next_value(args, &mut index, argument)?;
                if value.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空文件路径"));
                }
                options.output = Some(PathBuf::from(value));
            }
            value if value.starts_with('-') && value != "-" => {
                return Err(format!(
                    "未知错误上下文选项：{value}\n运行 `logloom error-context --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }
    if options
        .output
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err("--output 需要非空文件路径".to_string());
    }
    Ok(options)
}

fn print_error_context_help() {
    println!(
        "logloom error-context — 查看 ERROR、FATAL 与 CRITICAL 日志及前后上下文\n\n用法：\n  logloom error-context <日志文件...> [选项]\n  logloom 错误上下文 <日志文件...> [选项]\n  logloom error-context-export <日志文件...> [选项]\n  logloom 错误上下文导出 <日志文件...> [选项]\n\n选项：\n  --before <数量>    每条错误前显示的行数，默认 3（兼容 --前）\n  --after <数量>     每条错误后显示的行数，默认 3（兼容 --后）\n  --query <关键词>   仅显示包含关键词的错误（兼容 -q、--关键词）\n  --output <路径>    将纯文本结果写入文件（兼容 -o、--输出；使用 - 输出到标准输出）\n  -h, --help         显示此帮助\n\n支持用 - 从标准输入读取；输出保留来源和原始行号，命中行以 > 标记。\n\n示例：\n  logloom error-context ./app.log ./worker.log --before 5 --after 2 --query '连接超时'\n  logloom error-context-export ./app.log --output ./error-context.txt\n  cat app.log | logloom error-context - --before 1 --after 4"
    );
}

const EMPTY_ERROR_SUMMARY_MESSAGE: &str = "没有匹配的 ERROR、FATAL 或 CRITICAL 日志。";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ErrorSummaryCommand {
    Summary,
    Clusters,
}

impl ErrorSummaryCommand {
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Summary => ("error-summary", "错误摘要"),
            Self::Clusters => ("error-clusters", "错误归并"),
        }
    }
}

#[derive(Debug, Default)]
struct ErrorSummaryOptions {
    files: Vec<String>,
    format: Option<String>,
    share: bool,
    output: Option<PathBuf>,
    level: Option<String>,
    service: Option<String>,
    from: Option<String>,
    to: Option<String>,
    help: bool,
}

fn run_error_summary(args: &[String], command: ErrorSummaryCommand) -> Result<(), String> {
    let options = parse_error_summary_options(args, command)?;
    if options.help {
        match command {
            ErrorSummaryCommand::Summary => print_error_summary_help(),
            ErrorSummaryCommand::Clusters => print_error_clusters_help(),
        }
        return Ok(());
    }

    let (name, label) = command.names();
    let format = options
        .format
        .as_deref()
        .expect("error-summary parser validates --format");
    if options.files.is_empty() {
        return Err(format!(
            "{label}至少需要一个日志文件；运行 `logloom {name} --help` 查看用法"
        ));
    }

    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let filter = ErrorGroupFilter {
        level: options.level,
        service: options.service,
        from: options.from,
        to: options.to,
        ..ErrorGroupFilter::default()
    };
    let rendered = render_error_summary(&store.entries, &filter, format, options.share)?;

    if let Some(output) = options.output {
        std::fs::write(&output, rendered)
            .map_err(|error| format!("写入{label}文件 {} 失败：{error}", output.display()))?;
        println!("{label}已输出到 {}", output.display());
    } else if format == "text" {
        print!("{rendered}");
    } else {
        println!("{rendered}");
    }
    Ok(())
}

#[derive(Debug, Default)]
struct ErrorMessageRankingOptions {
    files: Vec<String>,
    query: String,
    source: Option<String>,
    service: Option<String>,
    level: Option<String>,
    from: Option<String>,
    to: Option<String>,
    top: Option<usize>,
    json: bool,
    help: bool,
}

fn run_error_message_ranking(args: &[String]) -> Result<(), String> {
    let options = parse_error_message_ranking_options(args)?;
    if options.help {
        print_error_message_ranking_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "错误消息排名至少需要一个日志文件；运行 `logloom error-message-rank --help` 查看用法"
                .to_string(),
        );
    }

    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let report = filtered_error_message_ranking_report(&store, &options);
    if options.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report)
                .map_err(|error| format!("序列化错误消息排名失败：{error}"))?
        );
    } else {
        print!("{}", render_error_message_ranking(&report));
    }
    Ok(())
}

fn parse_error_message_ranking_options(
    args: &[String],
) -> Result<ErrorMessageRankingOptions, String> {
    let mut options = ErrorMessageRankingOptions::default();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "-q" | "--query" | "--关键词" => {
                options.query = next_value(args, &mut index, argument)?;
                if options.query.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空关键词"));
                }
            }
            "--source" | "--file" | "--来源" => {
                let source = next_value(args, &mut index, argument)?;
                if source.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空文件来源"));
                }
                options.source = Some(source);
            }
            "--service" | "--服务" => {
                let service = next_value(args, &mut index, argument)?;
                if service.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空服务名"));
                }
                options.service = Some(service);
            }
            "--level" | "--级别" => {
                let level = next_value(args, &mut index, argument)?;
                if level.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(level);
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "--top" | "--前" => {
                let value = next_value(args, &mut index, argument)?;
                let count = value
                    .parse::<usize>()
                    .ok()
                    .filter(|count| *count > 0)
                    .ok_or_else(|| format!("选项 {argument} 需要大于 0 的整数"))?;
                options.top = Some(count);
            }
            "--json" => options.json = true,
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知错误消息排名选项：{value}\n运行 `logloom error-message-rank --help` 查看用法"
                ));
            }
            path => options.files.push(path.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    Ok(options)
}

fn filtered_error_message_ranking_report(
    store: &LogStore,
    options: &ErrorMessageRankingOptions,
) -> ErrorMessageRankingReport {
    let matching_entries = store
        .search(&SearchFilter {
            query: options.query.clone(),
            ..SearchFilter::default()
        })
        .into_iter()
        .filter_map(|id| store.entries.get(id).cloned())
        .collect::<Vec<_>>();
    let filter = ErrorGroupFilter {
        source: options.source.clone(),
        service: options.service.clone(),
        level: options.level.clone(),
        from: options.from.clone(),
        to: options.to.clone(),
    };
    let mut report = error_message_ranking_report(&matching_entries, &filter);
    if let Some(top) = options.top {
        report.rankings.truncate(top);
    }
    report
}

fn render_error_message_ranking(report: &ErrorMessageRankingReport) -> String {
    let mut output = String::new();
    let _ = writeln!(
        output,
        "错误消息排名：{} 种消息，{} 条错误日志",
        report.total, report.total_entries
    );
    if report.rankings.is_empty() {
        output.push_str("没有匹配的 ERROR、FATAL 或 CRITICAL 日志。\n");
        return output;
    }

    for (index, ranking) in report.rankings.iter().enumerate() {
        let _ = writeln!(
            output,
            "\n{}. {} 次 — {}",
            index + 1,
            ranking.count,
            ranking.message
        );
        let first_timestamp = ranking.first_timestamp.as_deref().unwrap_or("未解析");
        let last_timestamp = ranking.last_timestamp.as_deref().unwrap_or("未解析");
        let _ = writeln!(output, "   时间范围：{first_timestamp} 至 {last_timestamp}");
        for entry in &ranking.entries {
            let timestamp = entry.timestamp.as_deref().unwrap_or("未解析");
            let _ = writeln!(
                output,
                "   {}:{} [{}] {}",
                entry.source, entry.line_number, timestamp, entry.raw
            );
            let source = shell_quote(&entry.source);
            let _ = writeln!(
                output,
                "   logloom context --file {source} --line {}",
                entry.line_number
            );
        }
    }
    output
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn print_error_message_ranking_help() {
    println!(
        "logloom error-message-rank — 按原始错误消息统计排名\n\n用法：\n  logloom error-message-rank <日志文件...> [选项]\n  logloom 错误消息排行 <日志文件...> [选项]\n  logloom error-message-rank - [选项]\n\n选项：\n  --top <数量>        限制排行条目数（兼容 --前；默认显示全部）\n  --query <关键词>    按日志原文或消息搜索（兼容 -q、--关键词）\n  --source <文件>     仅统计指定日志来源（兼容 --file、--来源）\n  --service <服务>    仅统计指定服务（兼容 --服务）\n  --level <级别>      仅统计指定错误级别（兼容 --级别）\n  --from <时间>       包含此时间及之后的日志（兼容 --起始时间）\n  --to <时间>         包含此时间及之前的日志（兼容 --结束时间）\n  --json              输出 JSON\n  -h, --help          显示此帮助\n\n查询按不区分大小写的词项匹配日志原文或消息，多个词项必须全部命中。排名使用完整消息文本，不合并动态编号；按次数降序排列，并列时按消息文本升序排列。时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳，时间边界包含在结果中。文本结果列出每条日志的来源和行号，可用 logloom context --file <文件> --line <行号> 展开上下文。旧命令 error-message-ranking 和 错误消息排名 仍可使用。\n\n示例：\n  logloom error-message-rank ./app.log --level ERROR --top 10\n  logloom 错误消息排行 ./app.log ./worker.log --query 'connection timeout' --json\n  logloom error-message-rank - --from 2026-12-01"
    );
}

/// Run a small, deterministic end-to-end check for the error grouping report.
///
/// This command deliberately uses the checked-in fixtures so it can be run
/// directly with `cargo run -- smoke-error-groups` without starting the web
/// server or depending on a browser runtime.
fn run_smoke_error_groups(args: &[String]) -> Result<(), String> {
    if args
        .iter()
        .any(|argument| argument == "-h" || argument == "--help")
    {
        println!(
            "logloom smoke-error-groups — 校验错误分组样例\n\n用法：\n  logloom smoke-error-groups\n\n读取 examples/error_groups/ 中的 API 和 worker 样例，校验分组计数、首尾位置和原始日志。"
        );
        return Ok(());
    }
    if let Some(argument) = args.first() {
        return Err(format!(
            "smoke-error-groups 不接受参数：{argument}；运行 `logloom smoke-error-groups --help` 查看用法"
        ));
    }

    let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/error_groups");
    let api_path = fixture_root.join("api.jsonl");
    let worker_path = fixture_root.join("worker.jsonl");
    let mut store = LogStore::new();
    for path in [&api_path, &worker_path] {
        store
            .load_path(path)
            .map_err(|error| format!("读取错误分组样例 {} 失败：{error}", path.display()))?;
    }

    let report = error_group_report(&store.entries, &ErrorGroupFilter::default());
    if report.total_entries != 16 || report.total_groups != 5 {
        return Err(format!(
            "错误分组样例汇总不符合预期：{} 条错误日志、{} 个分组",
            report.total_entries, report.total_groups
        ));
    }

    let database_signature = "database connection pool exhausted for request <request_id>";
    let database_group = report
        .groups
        .iter()
        .find(|group| group.level == "ERROR" && group.normalized_message == database_signature)
        .ok_or_else(|| "未找到数据库连接池错误分组".to_string())?;
    if database_group.count != 12
        || database_group.first_source != api_path.to_string_lossy()
        || database_group.first_line_number != 2
        || database_group.last_source != worker_path.to_string_lossy()
        || database_group.last_line_number != 4
        || database_group
            .entries
            .iter()
            .any(|entry| entry.raw.is_empty())
    {
        return Err("数据库连接池错误分组的次数、位置或原始日志不符合预期".to_string());
    }

    let expected_singletons = [
        ("FATAL", "worker startup failed after retries attempt 31"),
        ("FATAL", "worker startup failed after retries attempt 32"),
        ("FATAL", "worker startup failed after retries attempt 33"),
        ("CRITICAL", "certificate signature mismatch"),
    ];
    for (level, message) in expected_singletons {
        let group = report
            .groups
            .iter()
            .find(|group| group.level == level && group.normalized_message == message)
            .ok_or_else(|| format!("未找到 {level} 分组：{message}"))?;
        if group.count != 1
            || group
                .entries
                .first()
                .is_none_or(|entry| entry.raw.is_empty())
        {
            return Err(format!("{level} 分组的次数或原始日志不符合预期：{message}"));
        }
    }

    println!(
        "smoke-error-groups 通过：{} 条错误日志，{} 个分组",
        report.total_entries, report.total_groups
    );
    for group in &report.groups {
        println!(
            "[{}] {} 次，首次 {}:{}，最后 {}:{}",
            group.level,
            group.count,
            group.first_source,
            group.first_line_number,
            group.last_source,
            group.last_line_number
        );
        for entry in &group.entries {
            println!("  原文：{}", entry.raw);
        }
    }

    let empty_report = error_group_report(&[], &ErrorGroupFilter::default());
    let empty_markdown = render_error_summary_markdown(&empty_report, &ErrorGroupFilter::default());
    if !empty_markdown.contains(EMPTY_ERROR_SUMMARY_MESSAGE) {
        return Err("无分组错误摘要缺少简体中文提示".to_string());
    }
    println!("无分组提示：{EMPTY_ERROR_SUMMARY_MESSAGE}");
    Ok(())
}

fn parse_error_summary_options(
    args: &[String],
    command: ErrorSummaryCommand,
) -> Result<ErrorSummaryOptions, String> {
    let (name, label) = command.names();
    let accepts_text = command == ErrorSummaryCommand::Clusters;
    let mut options = ErrorSummaryOptions::default();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--format" => options.format = Some(next_value(args, &mut index, argument)?),
            "--share" => options.share = true,
            "--output" | "-o" => {
                options.output = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            "--level" | "--级别" => {
                let level = next_value(args, &mut index, argument)?;
                if level.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(level);
            }
            "--service" | "--服务" => {
                let service = next_value(args, &mut index, argument)?;
                if service.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空服务名"));
                }
                options.service = Some(service);
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知{label}选项：{value}\n运行 `logloom {name} --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }

    if let Some(format) = options.format.as_mut() {
        *format = format.trim().to_ascii_lowercase();
        let is_report_format = matches!(format.as_str(), "json" | "markdown" | "html");
        let is_text_format = accepts_text && format == "text";
        if !(is_report_format || is_text_format) {
            let supported = if accepts_text {
                "text、json、markdown 或 html"
            } else {
                "json、markdown 或 html"
            };
            return Err(format!("{label}格式必须是 {supported}，收到：{format}"));
        }
    } else if !options.help {
        if !accepts_text {
            return Err(
                "错误摘要需要 --format json|markdown|html；运行 `logloom error-summary --help` 查看用法"
                    .to_string(),
            );
        }
        options.format = Some("text".to_string());
    }
    if options.share {
        if let Some(format @ ("text" | "markdown")) = options.format.as_deref() {
            return Err(format!(
                "--share 不支持 {format}；请使用 --format json --share 或 --format html 导出脱敏摘要"
            ));
        }
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    if options
        .output
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err("--output 需要非空文件路径".to_string());
    }
    Ok(options)
}

fn render_error_summary(
    entries: &[LogEntry],
    filter: &ErrorGroupFilter,
    format: &str,
    share: bool,
) -> Result<String, String> {
    match format {
        "text" => Ok(render_error_clusters_table(&error_group_report(
            entries, filter,
        ))),
        "json" if share => serde_json::to_string_pretty(&error_group_export(entries, filter))
            .map_err(|error| format!("序列化错误摘要失败：{error}")),
        "json" => serde_json::to_string_pretty(&error_group_report(entries, filter))
            .map_err(|error| format!("序列化错误摘要失败：{error}")),
        "markdown" => Ok(render_error_summary_markdown(
            &error_group_report(entries, filter),
            filter,
        )),
        "html" => Ok(render_error_group_export_html(&error_group_export(
            entries, filter,
        ))),
        _ => unreachable!("error-summary parser validates --format"),
    }
}

fn render_error_clusters_table(report: &ErrorGroupReport) -> String {
    if report.groups.is_empty() {
        return format!("{EMPTY_ERROR_SUMMARY_MESSAGE}\n");
    }

    let mut table = String::from(
        "次数 | 级别 | 首次出现时间 | 最近出现时间 | 首次位置 | 最近位置 | 规范化消息\n\
         ---: | --- | --- | --- | --- | --- | ---\n",
    );
    for group in &report.groups {
        let first_timestamp = group.first_timestamp.as_deref().unwrap_or("无可识别时间");
        let last_timestamp = group.last_timestamp.as_deref().unwrap_or("无可识别时间");
        let _ = writeln!(
            table,
            "{} | {} | {} | {} | {}:{} | {}:{} | {}",
            group.count,
            escape_text_table_cell(&group.level),
            escape_text_table_cell(first_timestamp),
            escape_text_table_cell(last_timestamp),
            escape_text_table_cell(&group.first_source),
            group.first_line_number,
            escape_text_table_cell(&group.last_source),
            group.last_line_number,
            escape_text_table_cell(&group.normalized_message)
        );
    }
    table
}

fn render_error_summary_markdown(report: &ErrorGroupReport, filter: &ErrorGroupFilter) -> String {
    let mut markdown = String::new();
    let _ = writeln!(markdown, "# 错误摘要\n");
    let _ = writeln!(markdown, "- 错误条目：{}", report.total_entries);
    let _ = writeln!(markdown, "- 错误分组：{}", report.total_groups);
    let from = filter
        .from
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "不限".to_string());
    let to = filter
        .to
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "不限".to_string());
    let level = filter
        .level
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "全部错误级别".to_string());
    let service = filter
        .service
        .as_deref()
        .map(markdown_escape)
        .unwrap_or_else(|| "全部服务".to_string());
    let _ = writeln!(markdown, "- 时间范围：{from} 至 {to}（包含边界）");
    let _ = writeln!(markdown, "- 级别：{level}");
    let _ = writeln!(markdown, "- 服务：{service}\n");
    if report.groups.is_empty() {
        let _ = writeln!(markdown, "{EMPTY_ERROR_SUMMARY_MESSAGE}");
        return markdown;
    }

    for (index, group) in report.groups.iter().enumerate() {
        let _ = writeln!(
            markdown,
            "## {}. [{}] {}\n",
            index + 1,
            markdown_escape(&group.level),
            markdown_escape(&group.message)
        );
        let _ = writeln!(markdown, "- 次数：{}", group.count);
        let first_timestamp = group
            .first_timestamp
            .as_deref()
            .map(markdown_escape)
            .unwrap_or_else(|| "无可识别时间".to_string());
        let last_timestamp = group
            .last_timestamp
            .as_deref()
            .map(markdown_escape)
            .unwrap_or_else(|| "无可识别时间".to_string());
        let _ = writeln!(markdown, "- 首次出现时间：{first_timestamp}");
        let _ = writeln!(markdown, "- 最近出现时间：{last_timestamp}");
        if !group.error_type.is_empty() {
            let _ = writeln!(
                markdown,
                "- 错误类型：{}",
                markdown_escape(&group.error_type)
            );
        }
        if !group.services.is_empty() {
            let services = group
                .services
                .iter()
                .map(|service| markdown_escape(service))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(markdown, "- 服务：{services}");
        }
        let _ = writeln!(
            markdown,
            "- 首次位置：{}:{}",
            markdown_escape(&group.first_source),
            group.first_line_number
        );
        let _ = writeln!(
            markdown,
            "- 最后位置：{}:{}\n",
            markdown_escape(&group.last_source),
            group.last_line_number
        );
        markdown.push_str("| 来源 | 行号 | 时间 | 服务 | 原始日志 |\n");
        markdown.push_str("| --- | ---: | --- | --- | --- |\n");
        for entry in &group.entries {
            let service = service_for_entry(entry).unwrap_or_default();
            let timestamp = entry.timestamp.as_deref().unwrap_or_default();
            let _ = writeln!(
                markdown,
                "| {} | {} | {} | {} | {} |",
                markdown_escape(&entry.source),
                entry.line_number,
                markdown_escape(timestamp),
                markdown_escape(service),
                markdown_escape(&entry.raw)
            );
        }
        markdown.push('\n');
    }
    markdown
}

fn markdown_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('\n', "<br>")
        .replace('\r', "")
}

fn service_for_entry(entry: &LogEntry) -> Option<&str> {
    entry
        .fields
        .iter()
        .filter(|(key, _)| {
            key.eq_ignore_ascii_case("service") || key.eq_ignore_ascii_case("service.name")
        })
        .map(|(_, value)| value.trim())
        .find(|value| !value.is_empty())
}

fn print_error_summary_help() {
    println!(
        "logloom error-summary — 汇总 ERROR、FATAL 和 CRITICAL 日志\n\n用法：\n  logloom error-summary <日志文件...> --format json|markdown|html [选项]\n  logloom 错误摘要 <日志文件...> --format json|markdown|html [选项]\n\n选项：\n  --format <格式>      输出 json、markdown 或 html\n  --share              导出脱敏 JSON（仅 json、html 支持；HTML 始终自动脱敏）\n  --output <路径>      写入指定文件，省略时输出到标准输出（兼容 -o）\n  --from <时间>        包含此时间及之后的日志\n  --to <时间>          包含此时间及之前的日志\n  --level <级别>        仅汇总指定级别（兼容 --级别）\n  --service <服务>      仅汇总指定服务（兼容 --服务）\n  -h, --help            显示此帮助\n\n时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳，边界包含在结果中。分组会归一化 request_id、trace_id 等动态编号，并保留每条日志的来源和行号。\nJSON 默认包含完整原始日志、服务和来源位置；分享 JSON 必须加 --share。HTML 自动脱敏，每组最多保留 3 条安全样例，不包含原始日志和完整来源路径。Markdown 保留完整原始日志，不支持 --share，请勿直接分享。\n\n示例：\n  logloom error-summary ./api.log ./worker.log --format json --output ./errors.json\n  logloom error-summary ./app.log --format json --share --output ./errors-share.json\n  logloom error-summary ./app.log --format markdown --level ERROR --service api\n  logloom error-summary ./app.log --format html --output ./errors.html"
    );
}

fn print_error_clusters_help() {
    println!(
        "logloom error-clusters — 归并 ERROR、FATAL 和 CRITICAL 日志\n\n用法：\n  logloom error-clusters <日志文件...> [选项]\n  logloom 错误归并 <日志文件...> [选项]\n\n选项：\n  --format <格式>      输出 text、json、markdown 或 html，省略时使用 text\n  --share              导出脱敏 JSON（仅 json、html 支持；HTML 始终自动脱敏）\n  --output <路径>      写入指定文件，省略时输出到标准输出（兼容 -o）\n  --from <时间>        包含此时间及之后的日志\n  --to <时间>          包含此时间及之前的日志\n  --level <级别>        仅汇总指定级别（兼容 --级别）\n  --service <服务>      仅汇总指定服务（兼容 --服务）\n  -h, --help            显示此帮助\n\n文本表格按出现次数从高到低显示每组的次数、级别、时间和来源位置。时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。"
    );
}

#[derive(Debug)]
struct DiagnosticExportOptions {
    files: Vec<String>,
    output: Option<PathBuf>,
    query: String,
    level: Option<String>,
    from: Option<String>,
    to: Option<String>,
    before: usize,
    after: usize,
    help: bool,
}

fn run_diagnostic_export(args: &[String]) -> Result<(), String> {
    let options = parse_diagnostic_export_options(args)?;
    if options.help {
        print_diagnostic_export_help();
        return Ok(());
    }

    let output = options.output.ok_or_else(|| {
        "诊断导出需要 --output 指定 Markdown 文件；运行 `logloom diagnostic-export --help` 查看用法"
            .to_string()
    })?;
    if options.files.is_empty() {
        return Err(
            "诊断导出至少需要一个日志文件；运行 `logloom diagnostic-export --help` 查看用法"
                .to_string(),
        );
    }

    let filter = SearchFilter {
        query: options.query,
        level: options.level,
        from: options.from,
        to: options.to,
        ..SearchFilter::default()
    };
    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(std::path::Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let export = build_diagnostic_export(&store, &filter, options.before, options.after);
    let hit_count = export.matched_count;
    let markdown = render_markdown(&export);
    std::fs::write(&output, markdown)
        .map_err(|error| format!("写入诊断导出文件 {} 失败：{error}", output.display()))?;
    println!(
        "诊断导出完成：命中 {hit_count} 条，输出到 {}",
        output.display()
    );
    eprintln!("{SHARE_WARNING}");
    Ok(())
}

fn parse_diagnostic_export_options(args: &[String]) -> Result<DiagnosticExportOptions, String> {
    let mut options = DiagnosticExportOptions {
        files: Vec::new(),
        output: None,
        query: String::new(),
        level: None,
        from: None,
        to: None,
        before: 3,
        after: 3,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--output" | "-o" => {
                options.output = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            "--query" | "-q" => {
                options.query = next_value(args, &mut index, argument)?;
            }
            "--level" | "--级别" => {
                let level = next_value(args, &mut index, argument)?;
                if level.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(level);
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "--before" | "--前" => {
                options.before =
                    parse_context_count(&next_value(args, &mut index, argument)?, argument)?;
            }
            "--after" | "--后" => {
                options.after =
                    parse_context_count(&next_value(args, &mut index, argument)?, argument)?;
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知诊断导出选项：{value}\n运行 `logloom diagnostic-export --help` 查看用法"
                ));
            }
            value => options.files.push(value.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    if options
        .output
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err("--output 需要非空文件路径".to_string());
    }
    Ok(options)
}

fn print_diagnostic_export_help() {
    println!(
        "logloom diagnostic-export — 导出带上下文的 Markdown 诊断报告

用法：
  logloom diagnostic-export <日志文件...> --output <路径> [选项]
  logloom 导出诊断 <日志文件...> --output <路径> [选项]

选项：
  --output <路径>     指定 Markdown 输出文件（兼容 -o）
  --query <关键词>    按关键词查找命中行（兼容 -q）
  --level <级别>      按 DEBUG、INFO、WARN、ERROR 等级筛选
  --from <时间>       筛选此时间及之后的日志
  --to <时间>         筛选此时间及之前的日志
  --before <N>        每条命中前的上下文行数，默认 3
  --after <N>         每条命中后的上下文行数，默认 3
  -h, --help          显示此帮助

报告包含命中行及同一来源的前后文。时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。
{SHARE_WARNING}

示例：
  logloom diagnostic-export ./app.log ./worker.log --output ./incident.md --query '连接超时' --level ERROR --before 5 --after 2"
    );
}

#[derive(Debug)]
struct FieldStatsOptions {
    files: Vec<String>,
    field: Option<String>,
    value: Option<String>,
    source: Option<String>,
    from: Option<String>,
    to: Option<String>,
    format: String,
    output: Option<PathBuf>,
    help: bool,
}

fn run_field_stats(args: &[String]) -> Result<(), String> {
    let options = parse_field_stats_options(args)?;
    if options.help {
        print_field_stats_help();
        return Ok(());
    }
    if options.files.is_empty() {
        return Err(
            "字段统计至少需要一个日志文件；运行 `logloom field-stats --help` 查看用法".to_string(),
        );
    }
    let field = options.field.as_deref().ok_or_else(|| {
        "字段统计需要 --field 指定分组字段；运行 `logloom field-stats --help` 查看用法".to_string()
    })?;
    if let Some(output_path) = options
        .output
        .as_deref()
        .filter(|path| *path != Path::new("-"))
    {
        validate_field_stats_output_path(output_path, &options.files)?;
    }

    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let report = field_stats_report(
        &store.entries,
        &FieldStatsFilter {
            field: field.to_string(),
            value: options.value,
            source: options.source,
            from: options.from,
            to: options.to,
        },
    );
    let content = match options.format.as_str() {
        "json" => render_field_stats_json(&report)?,
        "csv" => render_field_stats_csv(&report),
        _ => unreachable!("field stats format was validated while parsing"),
    };

    match options.output.as_deref() {
        Some(output_path) if output_path != Path::new("-") => {
            fs::write(output_path, content).map_err(|error| {
                format!("写入字段统计文件 {} 失败：{error}", output_path.display())
            })?;
            println!(
                "字段统计完成：{} 个值、{} 条日志，输出到 {}",
                report.total_groups,
                report.total_entries,
                output_path.display()
            );
        }
        _ => {
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(content.as_bytes())
                .map_err(|error| format!("写入标准输出失败：{error}"))?;
        }
    }
    Ok(())
}

fn parse_field_stats_options(args: &[String]) -> Result<FieldStatsOptions, String> {
    let mut options = FieldStatsOptions {
        files: Vec::new(),
        field: None,
        value: None,
        source: None,
        from: None,
        to: None,
        format: "json".to_string(),
        output: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--field" | "--字段" => {
                let field = next_value(args, &mut index, argument)?;
                if field.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空字段名"));
                }
                options.field = Some(field);
            }
            "--value" | "--值" => {
                options.value = Some(next_value(args, &mut index, argument)?);
            }
            "--source" | "--file" | "--来源" => {
                let source = next_value(args, &mut index, argument)?;
                if source.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空文件来源"));
                }
                options.source = Some(source);
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "--format" | "-f" => {
                let format = next_value(args, &mut index, argument)?;
                if !matches!(format.as_str(), "json" | "csv") {
                    return Err(format!(
                        "不支持的字段统计格式：{format}；请选择 json 或 csv"
                    ));
                }
                options.format = format;
            }
            "--output" | "-o" | "--输出" => {
                options.output = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知字段统计选项：{value}\n运行 `logloom field-stats --help` 查看用法"
                ));
            }
            path => options.files.push(path.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    if options
        .output
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err("--output 需要非空文件路径".to_string());
    }
    if options.value.is_some() && options.field.is_none() {
        return Err("选项 --value 需要同时指定 --field".to_string());
    }
    if options.field.is_none() && !options.help {
        return Err(
            "字段统计需要 --field 指定分组字段；运行 `logloom field-stats --help` 查看用法"
                .to_string(),
        );
    }
    Ok(options)
}

fn print_field_stats_help() {
    println!(
        "logloom field-stats — 按日志字段分组统计值与来源位置\n\n用法：\n  logloom field-stats <日志文件...> --field <字段> [选项]\n  logloom 字段统计 <日志文件...> --字段 <字段> [选项]\n\n选项：\n  --field <字段>      按指定结构化字段分组（兼容 --字段）\n  --value <文本>      只统计字段值包含此文本的日志（兼容 --值）\n  --source <文件>     仅统计指定日志来源（兼容 --file、--来源）\n  --from <时间>       筛选此时间及之后的日志\n  --to <时间>         筛选此时间及之前的日志\n  --format json|csv   选择 JSON 或 CSV 输出，默认 json\n  --output <路径>     写入文件；省略或指定 - 时输出到标准输出\n  -h, --help          显示此帮助\n\n时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。每个值包含计数、占比及首末命中日志的时间、来源、行号和 ID。\n\n示例：\n  logloom field-stats ./app.log ./worker.log --field status --from 2026-12-01 --format csv\n  logloom 字段统计 ./app.log --字段 service --值 api --输出 stats.json"
    );
}

fn render_field_stats_json(report: &FieldStatsReport) -> Result<String, String> {
    let groups = report
        .groups
        .iter()
        .map(|group| {
            json!({
                "value": group.value,
                "count": group.count,
                "share_percent": group.percentage,
                "first_id": group.first_id,
                "last_id": group.last_id,
                "first_timestamp": group.first_timestamp,
                "last_timestamp": group.last_timestamp,
                "first_source": group.first_source,
                "first_line_number": group.first_line_number,
                "last_source": group.last_source,
                "last_line_number": group.last_line_number,
            })
        })
        .collect::<Vec<_>>();
    let output = json!({
        "field": report.field,
        "recognized": report.recognized,
        "total_entries": report.total_entries,
        "total_groups": report.total_groups,
        "groups": groups,
    });
    serde_json::to_string_pretty(&output)
        .map_err(|error| format!("序列化字段统计 JSON 失败：{error}"))
}

fn render_field_stats_csv(report: &FieldStatsReport) -> String {
    let mut output = String::from(
        "field,value,count,share_percent,first_id,first_timestamp,first_source,first_line_number,last_id,last_timestamp,last_source,last_line_number\n",
    );
    for group in &report.groups {
        let row = [
            report.field.clone(),
            group.value.clone(),
            group.count.to_string(),
            group.percentage.to_string(),
            group.first_id.to_string(),
            group.first_timestamp.clone().unwrap_or_default(),
            group.first_source.clone(),
            group.first_line_number.to_string(),
            group.last_id.to_string(),
            group.last_timestamp.clone().unwrap_or_default(),
            group.last_source.clone(),
            group.last_line_number.to_string(),
        ];
        for (index, value) in row.iter().enumerate() {
            if index != 0 {
                output.push(',');
            }
            append_field_stats_csv_value(&mut output, value);
        }
        output.push('\n');
    }
    output
}

fn append_field_stats_csv_value(output: &mut String, value: &str) {
    if value.contains(',') || value.contains('"') || value.contains('\r') || value.contains('\n') {
        output.push('"');
        for character in value.chars() {
            if character == '"' {
                output.push('"');
            }
            output.push(character);
        }
        output.push('"');
    } else {
        output.push_str(value);
    }
}

fn validate_field_stats_output_path(output_path: &Path, files: &[String]) -> Result<(), String> {
    if files
        .iter()
        .filter(|path| path.as_str() != "-")
        .any(|path| same_path(output_path, Path::new(path)))
    {
        return Err(format!(
            "字段统计输出不能覆盖输入日志文件：{}",
            output_path.display()
        ));
    }
    Ok(())
}

#[derive(Debug)]
struct FilteredLogExportOptions {
    files: Vec<String>,
    format: Option<String>,
    output: Option<PathBuf>,
    query: String,
    level: Option<String>,
    from: Option<String>,
    to: Option<String>,
    source: Option<String>,
    field: Option<String>,
    value: Option<String>,
    help: bool,
}

fn run_filtered_log_export(args: &[String]) -> Result<(), String> {
    let options = parse_filtered_log_export_options(args)?;
    if options.help {
        print_filtered_log_export_help();
        return Ok(());
    }

    let format = options.format.as_deref().ok_or_else(|| {
        "日志导出需要 --format jsonl|csv；运行 `logloom export --help` 查看用法".to_string()
    })?;
    let output = options.output.ok_or_else(|| {
        "日志导出需要 --output 指定输出文件；运行 `logloom export --help` 查看用法".to_string()
    })?;
    if options.files.is_empty() {
        return Err(
            "日志导出至少需要一个日志文件；运行 `logloom export --help` 查看用法".to_string(),
        );
    }
    if options
        .files
        .iter()
        .filter(|path| path.as_str() != "-")
        .any(|path| same_path(&output, Path::new(path)))
    {
        return Err(format!(
            "日志导出不能覆盖输入日志文件：{}",
            output.display()
        ));
    }

    let filter = SearchFilter {
        query: options.query,
        level: options.level,
        source: options.source,
        from: options.from,
        to: options.to,
        field: options.field,
        value: options.value,
    };
    let mut store = LogStore::new();
    let mut stdin_loaded = false;
    for path in &options.files {
        if path == "-" {
            if stdin_loaded {
                continue;
            }
            stdin_loaded = true;
            let stdin = std::io::stdin();
            store
                .load_reader(std::io::BufReader::new(stdin.lock()), "stdin")
                .map_err(|error| format!("读取标准输入失败：{error}"))?;
            continue;
        }
        store
            .load_path(std::path::Path::new(path))
            .map_err(|error| format!("读取日志文件 {path} 失败：{error}"))?;
    }

    let matching_ids = store.search(&filter);
    let matching_entries = matching_ids
        .iter()
        .filter_map(|id| store.entries.get(*id))
        .collect::<Vec<_>>();
    let content = match format {
        "jsonl" => logloom::filtered_log_export::render_jsonl(&matching_entries)
            .map_err(|error| format!("序列化 JSONL 导出失败：{error}"))?,
        "csv" => logloom::filtered_log_export::render_csv(&matching_entries),
        _ => unreachable!("export format was validated while parsing"),
    };
    std::fs::write(&output, content)
        .map_err(|error| format!("写入日志导出文件 {} 失败：{error}", output.display()))?;

    if matching_entries.is_empty() {
        println!("没有匹配的日志；已写入空导出文件：{}", output.display());
    } else {
        println!(
            "日志导出完成：命中 {} 条，输出到 {}",
            matching_entries.len(),
            output.display()
        );
    }
    Ok(())
}

fn parse_filtered_log_export_options(args: &[String]) -> Result<FilteredLogExportOptions, String> {
    let mut options = FilteredLogExportOptions {
        files: Vec::new(),
        format: None,
        output: None,
        query: String::new(),
        level: None,
        from: None,
        to: None,
        source: None,
        field: None,
        value: None,
        help: false,
    };
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--format" | "-f" => {
                let format = next_value(args, &mut index, argument)?;
                if !matches!(format.as_str(), "jsonl" | "csv") {
                    return Err(format!(
                        "不支持的日志导出格式：{format}；请选择 jsonl 或 csv"
                    ));
                }
                options.format = Some(format);
            }
            "--output" | "-o" => {
                options.output = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            "--query" | "-q" => {
                options.query = next_value(args, &mut index, argument)?;
            }
            "--level" | "--级别" => {
                let level = next_value(args, &mut index, argument)?;
                if level.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空级别"));
                }
                options.level = Some(level);
            }
            "--from" | "--起始时间" => {
                options.from = Some(next_value(args, &mut index, argument)?);
            }
            "--to" | "--结束时间" => {
                options.to = Some(next_value(args, &mut index, argument)?);
            }
            "--source" | "--file" => {
                let source = next_value(args, &mut index, argument)?;
                if source.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空文件来源"));
                }
                options.source = Some(source);
            }
            "--field" | "--字段" => {
                let field = next_value(args, &mut index, argument)?;
                if field.trim().is_empty() {
                    return Err(format!("选项 {argument} 需要非空字段名"));
                }
                options.field = Some(field);
            }
            "--value" | "--值" => {
                options.value = Some(next_value(args, &mut index, argument)?);
            }
            "-" => options.files.push(argument.to_string()),
            value if value.starts_with('-') => {
                return Err(format!(
                    "未知日志导出选项：{value}\n运行 `logloom export --help` 查看用法"
                ));
            }
            path => options.files.push(path.to_string()),
        }
        index += 1;
    }

    for (option, value) in [
        ("--from", options.from.as_deref()),
        ("--to", options.to.as_deref()),
    ] {
        if value.is_some_and(|value| logloom::time_navigation::parse_timestamp(value).is_none()) {
            return Err(format!(
                "{option} 时间格式无效；请使用 YYYY-MM-DD、ISO 时间或 Unix 时间戳"
            ));
        }
    }
    if let (Some(from), Some(to)) = (options.from.as_deref(), options.to.as_deref()) {
        if !logloom::time_navigation::at_or_before(from, to) {
            return Err("--from 不能晚于 --to".to_string());
        }
    }
    if options
        .output
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err("--output 需要非空文件路径".to_string());
    }
    if options.value.is_some() && options.field.is_none() {
        return Err("选项 --value 需要同时指定 --field".to_string());
    }
    if options.format.is_none() && !options.help {
        return Err(
            "日志导出需要 --format jsonl|csv；运行 `logloom export --help` 查看用法".to_string(),
        );
    }
    Ok(options)
}

fn print_filtered_log_export_help() {
    println!(
        "logloom export — 按筛选条件导出日志为 JSONL 或 CSV\n\n用法：\n  logloom export <日志文件...> --format jsonl|csv --output <路径> [筛选选项]\n  logloom 日志导出 <日志文件...> --format jsonl|csv --output <路径> [筛选选项]\n\n筛选选项：\n  --query <关键词>    匹配日志原文或消息（兼容 -q）\n  --level <级别>      按 DEBUG、INFO、WARN、ERROR 等级筛选\n  --from <时间>       筛选此时间及之后的日志\n  --to <时间>         筛选此时间及之前的日志\n  --source <文件>     仅筛选指定来源（兼容 --file）\n  --field <字段>      要求日志包含指定字段\n  --value <值>        筛选字段值包含的文本，需同时指定 --field\n  -h, --help          显示此帮助\n\n时间支持 YYYY-MM-DD、ISO 时间或 Unix 时间戳。无匹配时 JSONL 输出空文件，CSV 仍包含标题行。\n\n示例：\n  logloom export ./app.log ./worker.log --format jsonl --output ./errors.jsonl --level ERROR --query '连接超时'\n  logloom export ./app.jsonl --format csv --output ./auth.csv --field user --value alice"
    );
}

#[derive(Default)]
struct Options {
    source: Option<String>,
    level: Option<String>,
    query: Option<String>,
    id: Option<String>,
    store_path: Option<PathBuf>,
    output: Option<PathBuf>,
    json: bool,
    help: bool,
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_str();
        match argument {
            "-h" | "--help" => options.help = true,
            "--json" => options.json = true,
            "-q" | "--query" => {
                options.query = Some(next_value(args, &mut index, argument)?);
            }
            "--source" | "--file" => {
                options.source = Some(next_value(args, &mut index, argument)?);
            }
            "--level" | "--级别" => {
                options.level = Some(next_value(args, &mut index, argument)?);
            }
            "--id" | "--show" => {
                options.id = Some(next_value(args, &mut index, argument)?);
            }
            "--store" => {
                options.store_path = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            "--output" | "--输出" => {
                options.output = Some(PathBuf::from(next_value(args, &mut index, argument)?));
            }
            _ if argument.starts_with('-') => {
                return Err(format!(
                    "未知书签选项：{argument}\n运行 `logloom bookmarks --help` 查看用法"
                ));
            }
            value if options.query.is_none() => options.query = Some(value.to_string()),
            value => {
                return Err(format!(
                    "多余参数：{value}\n运行 `logloom bookmarks --help` 查看用法"
                ));
            }
        }
        index += 1;
    }
    if options
        .output
        .as_ref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err("--output 需要非空文件路径".to_string());
    }
    Ok(options)
}

fn next_value(args: &[String], index: &mut usize, option: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("选项 {option} 需要一个值"))
}

fn render_bookmark_json(bookmarks: &[&Bookmark]) -> Result<String, String> {
    serde_json::to_string_pretty(bookmarks).map_err(|error| format!("序列化书签失败：{error}"))
}

fn validate_bookmark_export_path(
    output_path: &Path,
    store_path: &Path,
    bookmarks: &[Bookmark],
) -> Result<(), String> {
    if same_path(output_path, store_path)
        || bookmarks
            .iter()
            .any(|bookmark| same_path(output_path, Path::new(&bookmark.source)))
    {
        return Err(format!(
            "导出文件不能覆盖书签存储文件或已收藏的日志源文件：{}",
            output_path.display()
        ));
    }
    Ok(())
}

fn same_path(left: &Path, right: &Path) -> bool {
    #[cfg(unix)]
    if let (Ok(left), Ok(right)) = (std::fs::metadata(left), std::fs::metadata(right)) {
        use std::os::unix::fs::MetadataExt;
        if left.dev() == right.dev() && left.ino() == right.ino() {
            return true;
        }
    }
    if let (Ok(left), Ok(right)) = (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        return left == right;
    }
    match (normalized_path(left), normalized_path(right)) {
        (Some(left), Some(right)) => left == right,
        _ => left == right,
    }
}

fn normalized_path(path: &Path) -> Option<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };

    if let (Some(parent), Some(file_name)) = (absolute.parent(), absolute.file_name()) {
        if let Ok(parent) = std::fs::canonicalize(parent) {
            return Some(parent.join(file_name));
        }
    }

    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Some(normalized)
}

fn print_text(bookmarks: &[&Bookmark], path: &std::path::Path) {
    if bookmarks.is_empty() {
        println!("没有找到排查线索（书签文件：{}）", path.display());
        return;
    }
    println!("排查线索（{} 条）", bookmarks.len());
    for bookmark in bookmarks {
        let level = bookmark
            .level
            .as_deref()
            .map(|value| format!(" [{value}]"))
            .unwrap_or_default();
        let timestamp = bookmark
            .timestamp
            .as_deref()
            .map(|value| format!(" {value}"))
            .unwrap_or_default();
        println!(
            "- {}:{}{}{}",
            bookmark.source, bookmark.line_number, level, timestamp
        );
        println!("  回看位置：{}:{}", bookmark.source, bookmark.line_number);
        println!("  日志：{}", bookmark.message);
        if !bookmark.note.is_empty() {
            println!("  备注：{}", bookmark.note);
        }
        if !bookmark.context.is_empty() {
            println!("  上下文：");
            for line in &bookmark.context {
                let marker = if line.line_number == bookmark.line_number {
                    " *"
                } else {
                    "  "
                };
                println!("   {marker} {}: {}", line.line_number, line.raw);
            }
        }
    }
}

fn print_help() {
    println!(
        "logloom bookmarks — 查看与导出排查线索\n\n用法：\n  logloom bookmarks [选项]\n  logloom clues [选项]\n\n选项：\n  --file <文件>       仅显示指定日志文件的书签\n  --source <文件>     --file 的同义写法\n  --level <级别>      仅显示指定日志级别的书签（兼容 --级别）\n  -q, --query <词>    按文件、日志内容或备注关键词筛选\n  --id <ID>           只显示指定书签（ID 为 文件::行号）\n  --json              将完整书签列表以 JSON 输出到标准输出\n  --output <文件>     将筛选后的书签导出为本地 JSON 文件（兼容 --输出；保留来源、行号、原始日志和上下文）\n  --store <文件>      指定书签存储文件，默认使用 LOGLOOM_BOOKMARKS，或当前工作目录下的 .logloom-bookmarks.json\n  -h, --help          显示此帮助\n\n示例：\n  logloom bookmarks\n  logloom bookmarks --file ./app.log --query 数据库\n  logloom bookmarks --level ERROR --json\n  logloom bookmarks --输出 ./bookmarks.json --file ./app.log"
    );
}

#[cfg(test)]
mod tests {
    use super::{
        error_context_matches, error_events_from_store, error_log_comparison_notice,
        error_log_comparison_side_notice, error_log_source_locations, error_peaks_for_options,
        filter_comparison_level, filtered_error_message_ranking_report,
        format_error_timeline_timestamp, is_markdown_request_timeline_invocation,
        parse_diagnostic_export_options, parse_error_context_options, parse_error_events_options,
        parse_error_message_ranking_options, parse_error_peaks_options,
        parse_error_summary_options, parse_error_timeline_options, parse_error_trend_options,
        parse_event_timeline_options, parse_field_stats_options, parse_filtered_log_export_options,
        parse_follow_options, parse_incident_brief_options,
        parse_markdown_request_timeline_options, parse_options, parse_saved_search_options,
        parse_time_bucket_summary_options, parse_trace_options, render_bookmark_json,
        render_error_message_ranking, render_error_peaks, render_error_summary,
        render_error_timeline_markdown, render_field_stats_csv, render_field_stats_json,
        render_time_bucket_summary_table, run_error_log_compare, run_filtered_log_export,
        run_follow, try_run, validate_bookmark_export_path, validate_error_context_output_path,
        validate_error_timeline_output_path, validate_event_timeline_output_path,
        validate_field_stats_output_path, validate_incident_brief_output_path,
        validate_time_bucket_summary_output_path, Bookmark, ErrorEventsOptions,
        ErrorSummaryCommand, FollowColorMode,
    };
    use logloom::error_groups::{error_group_report, ErrorGroupFilter};
    use logloom::error_peaks::{build_error_peaks, ErrorPeakGranularity};
    use logloom::error_timeline::{build_error_timeline, ErrorTimelineFilter};
    use logloom::field_stats::{field_stats_report, FieldStatsFilter};
    use logloom::log_comparison::{
        compare_error_logs, ErrorLogComparisonSide, ErrorLogTimestampRange,
    };
    use logloom::request_timeline::RequestIdentifierKind;
    use logloom::run_comparison::compare_entries_with_sources;
    use logloom::time_bucket_summary::build_time_bucket_summary;
    use logloom::LogStore;
    use std::path::Path;

    fn request_timeline_test_directory(label: &str) -> std::path::PathBuf {
        let unique_id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "logloom-{label}-{}-{unique_id}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn compare_level_filter_keeps_matching_added_removed_and_persistent_groups() {
        let mut before = LogStore::new();
        for (line, level, message) in [
            (1, "ERROR", "removed error"),
            (2, "ERROR", "persistent error"),
            (3, "ERROR", "increased error"),
            (4, "ERROR", "decreased error"),
            (5, "WARN", "warning only"),
        ] {
            before.append_line(
                "before.log",
                line,
                format!(r#"{{"level":"{level}","message":"{message}"}}"#),
            );
        }
        before.append_line(
            "before.log",
            7,
            r#"{"level":"ERROR","message":"decreased error"}"#,
        );

        let mut after = LogStore::new();
        for (line, level, message) in [
            (1, "ERROR", "added error"),
            (2, "ERROR", "persistent error"),
            (3, "ERROR", "increased error"),
            (4, "ERROR", "increased error"),
            (5, "ERROR", "decreased error"),
            (6, "WARN", "warning only"),
        ] {
            after.append_line(
                "after.log",
                line,
                format!(r#"{{"level":"{level}","message":"{message}"}}"#),
            );
        }

        let mut comparison = compare_entries_with_sources(
            &before.entries,
            &after.entries,
            "before.log",
            "after.log",
            false,
        );
        filter_comparison_level(&mut comparison, "error");

        assert_eq!(comparison.groups.len(), 5);
        assert!(comparison
            .groups
            .iter()
            .all(|group| group.level.as_deref() == Some("error")));
        assert_eq!(comparison.counts.added, 1);
        assert_eq!(comparison.counts.removed, 1);
        assert_eq!(comparison.counts.increased, 1);
        assert_eq!(comparison.counts.decreased, 1);
        assert_eq!(comparison.counts.unchanged, 1);
        assert_eq!(
            comparison.counts.increased + comparison.counts.decreased + comparison.counts.unchanged,
            3
        );
    }

    #[test]
    fn markdown_request_timeline_parser_accepts_repeated_inputs_and_preserves_legacy_routing() {
        let args = [
            "--request-id",
            "req-42",
            "--input",
            "api.log",
            "--input",
            "worker-logs",
            "--output",
            "timeline.md",
        ]
        .map(str::to_string);
        let options = parse_markdown_request_timeline_options(&args).unwrap();

        assert_eq!(options.request_id.as_deref(), Some("req-42"));
        assert_eq!(
            options.inputs,
            [Path::new("api.log"), Path::new("worker-logs")]
        );
        assert_eq!(options.output.as_deref(), Some(Path::new("timeline.md")));
        assert!(!options.help);
        assert!(is_markdown_request_timeline_invocation(&args));
        assert!(is_markdown_request_timeline_invocation(&[
            "--help".to_string()
        ]));
        assert!(!is_markdown_request_timeline_invocation(&[
            "req-42".to_string(),
            "api.log".to_string()
        ]));

        for invalid in [
            vec!["--request-id"],
            vec!["--request-id", "req-42", "--request-id", "req-43"],
            vec!["--input", "api.log", "unexpected.log"],
            vec!["--unknown"],
        ] {
            let invalid = invalid.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(
                parse_markdown_request_timeline_options(&invalid).is_err(),
                "expected invalid arguments to be rejected: {invalid:?}"
            );
        }
    }

    #[test]
    fn trace_options_parse_typed_trace_id() {
        let args = ["--request-id", "req-42", "--kind", "trace_id", "api.log"].map(str::to_string);
        let options = parse_trace_options(&args).unwrap();

        assert_eq!(options.request_id, "req-42");
        assert_eq!(options.kind, Some(RequestIdentifierKind::TraceId));
        assert_eq!(options.field, None);
        assert_eq!(options.paths, [Path::new("api.log")]);
    }

    #[test]
    fn trace_options_reject_field_and_kind_together() {
        let args = [
            "--request-id",
            "req-42",
            "--field",
            "request_id",
            "--kind",
            "trace_id",
        ]
        .map(str::to_string);

        assert!(parse_trace_options(&args)
            .unwrap_err()
            .contains("--field 与 --kind 不能同时使用"));
    }

    #[test]
    fn trace_options_reject_invalid_kind() {
        let args = ["--request-id", "req-42", "--kind", "span_id"].map(str::to_string);

        assert!(parse_trace_options(&args)
            .unwrap_err()
            .contains("标识类型必须是 request_id 或 trace_id"));
    }

    #[test]
    fn markdown_request_timeline_command_reads_multiple_inputs_and_sorts_duplicate_events() {
        let directory = request_timeline_test_directory("request-timeline-inputs");
        let logs = directory.join("logs");
        let nested_logs = logs.join("nested");
        std::fs::create_dir_all(&nested_logs).unwrap();

        let duplicate = r#"{"timestamp":"2025-01-01T00:00:01Z","request_id":"req-42","message":"duplicate event"}"#;
        let middle = r#"{"timestamp":"2025-01-01T00:00:02Z","request_id":"req-42","message":"middle event"}"#;
        let late =
            r#"{"timestamp":"2025-01-01T00:00:03Z","request_id":"req-42","message":"late event"}"#;
        let direct_input = directory.join("direct.jsonl");
        std::fs::write(&direct_input, format!("{duplicate}\n{late}\n")).unwrap();
        std::fs::write(logs.join("duplicate.jsonl"), format!("{duplicate}\n")).unwrap();
        std::fs::write(nested_logs.join("middle.jsonl"), format!("{middle}\n")).unwrap();

        let output = directory.join("timeline.md");
        let args = [
            "timeline",
            "--request-id",
            "req-42",
            "--input",
            direct_input.to_str().unwrap(),
            "--input",
            logs.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
        ]
        .map(str::to_string);
        assert!(try_run(&args).unwrap());

        let markdown = std::fs::read_to_string(&output).unwrap();
        assert_eq!(markdown.matches("### Event").count(), 4);
        assert_eq!(markdown.matches(duplicate).count(), 2);
        let first_duplicate = markdown.find(duplicate).unwrap();
        let second_duplicate = markdown[first_duplicate + duplicate.len()..]
            .find(duplicate)
            .map(|position| first_duplicate + duplicate.len() + position)
            .unwrap();
        let middle_position = markdown.find(middle).unwrap();
        let late_position = markdown.find(late).unwrap();
        assert!(first_duplicate < middle_position);
        assert!(second_duplicate < middle_position);
        assert!(middle_position < late_position);

        let no_match_output = directory.join("no-match.md");
        let no_match_args = [
            "timeline",
            "--request-id",
            "missing",
            "--input",
            direct_input.to_str().unwrap(),
            "--input",
            logs.to_str().unwrap(),
            "--output",
            no_match_output.to_str().unwrap(),
        ]
        .map(str::to_string);
        assert!(try_run(&no_match_args).unwrap());
        let no_match_markdown = std::fs::read_to_string(no_match_output).unwrap();
        assert!(no_match_markdown.contains("Request ID: missing"));
        assert!(no_match_markdown.contains("## Events"));
        assert!(!no_match_markdown.contains("### Event"));

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn error_log_compare_preserves_both_inputs_when_output_aliases_either() {
        let unique_id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "logloom-error-log-input-protection-{}-{unique_id}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let before = directory.join("before.jsonl");
        let after = directory.join("after.jsonl");
        let before_original = "{\"level\":\"ERROR\",\"message\":\"before original\"}\n";
        let after_original = "{\"level\":\"ERROR\",\"message\":\"after original\"}\n";
        std::fs::write(&before, before_original).unwrap();
        std::fs::write(&after, after_original).unwrap();

        for input in [&before, &after] {
            let mut outputs = vec![input.clone()];
            outputs.push(directory.join(".").join(input.file_name().unwrap()));
            #[cfg(unix)]
            {
                let symbolic_link = input.with_extension("symbolic-link");
                std::os::unix::fs::symlink(input, &symbolic_link).unwrap();
                outputs.push(symbolic_link);
                let hard_link = input.with_extension("hard-link");
                std::fs::hard_link(input, &hard_link).unwrap();
                outputs.push(hard_link);
            }

            for output in outputs {
                let args = vec![
                    before.to_string_lossy().into_owned(),
                    after.to_string_lossy().into_owned(),
                    "--output".to_string(),
                    output.to_string_lossy().into_owned(),
                ];
                let error = run_error_log_compare(&args).unwrap_err();
                assert!(error.contains("不能覆盖输入日志文件"), "{error}");
                assert_eq!(std::fs::read_to_string(&before).unwrap(), before_original);
                assert_eq!(std::fs::read_to_string(&after).unwrap(), after_original);
            }
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn error_window_compare_writes_grouped_markdown_with_rates_and_source_samples() {
        let directory = request_timeline_test_directory("error-window-markdown");
        let before = directory.join("before.jsonl");
        let after = directory.join("after.jsonl");
        let output = directory.join("comparison.md");
        std::fs::write(
            &before,
            concat!(
                "{\"timestamp\":\"2025-01-01T00:00:00Z\",\"level\":\"ERROR\",\"error_code\":\"E7\",\"message\":\"capacity | <full>\"}\n",
                "{\"timestamp\":\"2025-01-01T00:01:59Z\",\"level\":\"ERROR\",\"error_code\":\"E7\",\"message\":\"capacity retry | <full>\"}\n"
            ),
        )
        .unwrap();
        std::fs::write(
            &after,
            concat!(
                "{\"timestamp\":\"2025-01-01T00:03:30Z\",\"level\":\"ERROR\",\"error_code\":\"E7\",\"message\":\"capacity | <full>\"}\n",
                "{\"level\":\"ERROR\",\"error_code\":\"E7\",\"message\":\"timestamp missing\"}\n"
            ),
        )
        .unwrap();

        let args = [
            "error-window-compare",
            before.to_str().unwrap(),
            after.to_str().unwrap(),
            "--before-from",
            "2025-01-01T00:00:00Z",
            "--before-to",
            "2025-01-01T00:02:00Z",
            "--after-from",
            "2025-01-01T00:03:00Z",
            "--after-to",
            "2025-01-01T00:03:30Z",
            "--group-by",
            "error_code",
            "--markdown",
            output.to_str().unwrap(),
        ]
        .map(str::to_string);
        assert!(try_run(&args).unwrap());

        let markdown = std::fs::read_to_string(&output).unwrap();
        assert!(markdown.contains("分组字段：error\\_code"));
        assert!(markdown.contains("error\\_code=E7"));
        assert!(
            markdown.contains("增加 | ERROR | error\\_code=E7 | 2 | 1 | -1 | 1.000000 | 2.000000")
        );
        assert!(markdown.contains("之前 | "));
        assert!(markdown.contains("before.jsonl:1"));
        assert!(markdown.contains("capacity \\| &lt;full&gt;"));
        assert!(markdown.contains("缺少或无法解析时间戳的错误：1 条"));
        assert!(markdown.contains("未分配到窗口的错误"));

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn error_window_compare_rejects_zero_duration_and_incompatible_output_flags() {
        let base = [
            "error-window-compare",
            "missing.jsonl",
            "--before-from",
            "2025-01-01T00:00:00Z",
            "--before-to",
            "2025-01-01T00:00:00Z",
            "--after-from",
            "2025-01-01T00:01:00Z",
            "--after-to",
            "2025-01-01T00:02:00Z",
        ]
        .map(str::to_string);
        assert!(try_run(&base)
            .unwrap_err()
            .contains("时间窗口经过时间必须大于零"));

        let args = [
            "error-window-compare",
            "missing.jsonl",
            "--json",
            "--markdown",
            "comparison.md",
        ]
        .map(str::to_string);
        assert!(try_run(&args).unwrap_err().contains("不能同时使用"));

        let args = ["error-window-compare", "missing.jsonl", "--markdown"].map(str::to_string);
        assert!(try_run(&args).unwrap_err().contains("需要一个值"));
    }

    #[test]
    fn error_log_compare_rejects_invalid_arguments_before_reading_inputs() {
        for args in [
            vec![],
            vec!["before.log"],
            vec!["before.log", "after.log", "extra.log"],
        ] {
            let args = args.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(run_error_log_compare(&args)
                .unwrap_err()
                .contains("需要恰好两份日志"));
        }
        let args = [
            "before.log",
            "after.log",
            "--json",
            "--output",
            "report.json",
        ]
        .map(str::to_string);
        assert!(run_error_log_compare(&args)
            .unwrap_err()
            .contains("--json 与 --output 不能同时使用"));
    }

    #[test]
    fn error_log_source_locations_lists_all_sorted_unique_lines_by_source() {
        let mut store = LogStore::new();
        for (source, line_number) in [
            ("worker.log", 12),
            ("api.log", 9),
            ("api.log", 1),
            ("api.log", 4),
            ("worker.log", 2),
            ("api.log", 2),
            ("api.log", 4),
        ] {
            store.append_line(source, line_number, "ERROR connection failed");
        }

        assert_eq!(
            error_log_source_locations(&store.entries),
            vec!["api.log:1, 2, 4, 9", "worker.log:2, 12"]
        );
        assert!(error_log_source_locations(&[]).is_empty());
    }

    #[test]
    fn error_log_comparison_distinguishes_no_errors_from_unchanged_errors() {
        let mut before = LogStore::new();
        let mut after = LogStore::new();
        let empty = compare_error_logs("before.log", &before.entries, "after.log", &after.entries);
        assert_eq!(
            error_log_comparison_notice(&empty),
            Some("两侧日志均无可识别的错误记录，暂无错误分组可对比。")
        );
        before.append_line(
            "before.log",
            1,
            "{\"level\":\"INFO\",\"message\":\"ready\"}",
        );
        after.append_line("after.log", 1, "{\"level\":\"WARN\",\"message\":\"slow\"}");
        let no_errors =
            compare_error_logs("before.log", &before.entries, "after.log", &after.entries);
        assert_eq!(
            error_log_comparison_notice(&no_errors),
            Some("两侧日志均无可识别的错误记录，暂无错误分组可对比。")
        );

        let error = "{\"level\":\"ERROR\",\"message\":\"connection failed\"}";
        before.append_line("before.log", 2, error);
        after.append_line("after.log", 2, error);
        let unchanged =
            compare_error_logs("before.log", &before.entries, "after.log", &after.entries);
        assert_eq!(
            error_log_comparison_notice(&unchanged),
            Some("两侧错误分组及次数一致，未发现错误分组变化（无差异）。")
        );

        after.append_line("after.log", 3, error);
        let changed =
            compare_error_logs("before.log", &before.entries, "after.log", &after.entries);
        assert_eq!(error_log_comparison_notice(&changed), None);
    }

    #[test]
    fn error_log_comparison_side_notice_explains_empty_and_unrecognized_logs() {
        let timestamp_range = ErrorLogTimestampRange {
            earliest: None,
            latest: None,
        };
        let side = |source: &str, record_count, error_record_count, unrecognized_records| {
            ErrorLogComparisonSide {
                source: source.to_string(),
                record_count,
                error_record_count,
                unrecognized_records,
                timestamp_range: timestamp_range.clone(),
            }
        };

        assert_eq!(
            error_log_comparison_side_notice("发布前", &side("before.log", 0, 0, 0)),
            Some("发布前日志（before.log）为空，无法从该侧确认错误模式；新增或消失分类仅按已读取到的记录判定。".to_string())
        );
        assert_eq!(
            error_log_comparison_side_notice("发布后", &side("after.log", 2, 0, 2)),
            Some("发布后日志（after.log）有 2 条记录，但均无法识别日志级别；未将其计入错误模式，新增或消失分类仅按另一侧可识别的记录判定。".to_string())
        );
        assert_eq!(
            error_log_comparison_side_notice("发布前", &side("before.log", 3, 1, 1)),
            Some("发布前日志（before.log）有 1 条记录的级别无法识别，未将其计入错误模式；新增或消失分类仅按可识别记录判定。".to_string())
        );
        assert_eq!(
            error_log_comparison_side_notice("发布后", &side("after.log", 1, 1, 0)),
            None
        );
    }

    #[test]
    fn parses_follow_files_in_positional_and_option_forms() {
        let options = parse_follow_options(
            &[
                "app.log",
                "--file",
                "worker.log",
                "--文件",
                "metrics.log",
                "--file",
                "audit.log",
            ]
            .map(str::to_string),
        )
        .unwrap();

        assert_eq!(
            options.paths,
            ["app.log", "worker.log", "metrics.log", "audit.log"].map(std::path::PathBuf::from)
        );
        assert_eq!(options.color, FollowColorMode::Auto);
    }

    #[test]
    fn parses_follow_color_modes_and_chinese_alias() {
        for flag in ["--color", "--颜色"] {
            for (value, expected) in [
                ("auto", FollowColorMode::Auto),
                ("always", FollowColorMode::Always),
                ("never", FollowColorMode::Never),
            ] {
                let options = parse_follow_options(
                    &[
                        "app.log", flag, value, "--query", "timeout", "--level", "ERROR",
                    ]
                    .map(str::to_string),
                )
                .unwrap();

                assert_eq!(options.color, expected);
                assert_eq!(options.paths, [std::path::PathBuf::from("app.log")]);
                assert_eq!(options.query, "timeout");
                assert_eq!(options.level.as_deref(), Some("ERROR"));
            }
        }
    }

    #[test]
    fn follow_color_rejects_missing_and_invalid_modes() {
        for args in [vec!["--color"], vec!["--颜色", "--level", "ERROR"]] {
            let args = args.into_iter().map(str::to_string).collect::<Vec<_>>();
            assert!(parse_follow_options(&args)
                .unwrap_err()
                .contains("需要一个颜色模式"));
        }

        for value in ["", " ", "yes", "ALWAYS"] {
            let args = ["--color", value].map(str::to_string);
            let error = parse_follow_options(&args).unwrap_err();
            assert!(error.contains("无效"));
            assert!(error.contains("auto、always 或 never"));
        }
    }

    #[test]
    fn follow_color_auto_respects_terminal_and_no_color() {
        for is_terminal in [false, true] {
            for no_color in [false, true] {
                assert_eq!(
                    FollowColorMode::Auto.enabled(is_terminal, no_color),
                    is_terminal && !no_color
                );
                assert!(FollowColorMode::Always.enabled(is_terminal, no_color));
                assert!(!FollowColorMode::Never.enabled(is_terminal, no_color));
            }
        }
    }

    #[test]
    fn follow_file_option_requires_a_non_empty_path() {
        let missing_path = ["--file"].map(str::to_string);
        assert!(parse_follow_options(&missing_path)
            .unwrap_err()
            .contains("选项 --file 需要一个日志文件路径"));

        let next_option = ["--file", "--query", "timeout"].map(str::to_string);
        assert!(parse_follow_options(&next_option)
            .unwrap_err()
            .contains("选项 --file 需要一个日志文件路径"));

        let missing_query = ["--query", "--level", "ERROR"].map(str::to_string);
        assert!(parse_follow_options(&missing_query)
            .unwrap_err()
            .contains("选项 --query 需要一个关键词"));

        let missing_level = ["--level", "--file", "app.log"].map(str::to_string);
        assert!(parse_follow_options(&missing_level)
            .unwrap_err()
            .contains("选项 --level 需要一个级别"));

        let empty_path = ["--文件", "  "].map(str::to_string);
        assert!(parse_follow_options(&empty_path)
            .unwrap_err()
            .contains("选项 --file 需要非空日志文件路径"));
    }

    #[test]
    fn follow_options_without_paths_parse_as_empty() {
        assert!(parse_follow_options(&[]).unwrap().paths.is_empty());
    }

    #[test]
    fn follow_help_short_circuits_argument_validation() {
        assert!(run_follow(&["--file", "--query", "--help"].map(str::to_string)).is_ok());
    }

    #[test]
    fn follow_rejects_directories_before_opening_them() {
        let directory = std::env::temp_dir();
        let error = run_follow(&[directory.display().to_string()]).unwrap_err();
        assert!(error.contains("不是普通文件"));
    }

    #[test]
    fn parses_error_message_ranking_top_and_filters() {
        let defaults = parse_error_message_ranking_options(&["api.log".to_string()]).unwrap();
        assert_eq!(defaults.files, ["api.log"]);
        assert_eq!(defaults.top, None);
        assert!(!defaults.json);

        let options = parse_error_message_ranking_options(
            &[
                "api.log",
                "worker.log",
                "--top",
                "3",
                "--query",
                "charge failed",
                "--source",
                "api.log",
                "--service",
                "payments",
                "--level",
                "ERROR",
                "--from",
                "2026-12-14",
                "--to",
                "2026-12-15",
                "--json",
            ]
            .map(str::to_string),
        )
        .unwrap();
        assert_eq!(options.files, ["api.log", "worker.log"]);
        assert_eq!(options.top, Some(3));
        assert_eq!(options.query, "charge failed");
        assert_eq!(options.source.as_deref(), Some("api.log"));
        assert_eq!(options.service.as_deref(), Some("payments"));
        assert_eq!(options.level.as_deref(), Some("ERROR"));
        assert_eq!(options.from.as_deref(), Some("2026-12-14"));
        assert_eq!(options.to.as_deref(), Some("2026-12-15"));
        assert!(options.json);

        let alias =
            parse_error_message_ranking_options(&["api.log", "--前", "2"].map(str::to_string))
                .unwrap();
        assert_eq!(alias.top, Some(2));
    }

    #[test]
    fn error_message_ranking_rejects_invalid_top_values_and_filters() {
        for args in [
            vec!["api.log".to_string(), "--top".to_string()],
            ["api.log", "--top", "0"].map(str::to_string).to_vec(),
            ["api.log", "--top", "-1"].map(str::to_string).to_vec(),
            ["api.log", "--前", "nope"].map(str::to_string).to_vec(),
            ["api.log", "--query", " "].map(str::to_string).to_vec(),
            ["api.log", "--from", "not-a-time"]
                .map(str::to_string)
                .to_vec(),
            ["api.log", "--from", "2026-12-16", "--to", "2026-12-15"]
                .map(str::to_string)
                .to_vec(),
        ] {
            assert!(
                parse_error_message_ranking_options(&args).is_err(),
                "{args:?}"
            );
        }
    }

    #[test]
    fn error_message_ranking_query_filters_and_top_preserve_full_totals() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            10,
            r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","service":"payments","message":"Charge 41 failed"}"#,
        );
        store.append_line(
            "api.log",
            11,
            r#"{"timestamp":"2026-12-14T10:00:01Z","level":"ERROR","service":"payments","message":"Charge 41 failed"}"#,
        );
        store.append_line(
            "api.log",
            12,
            r#"{"timestamp":"2026-12-14T10:00:02Z","level":"ERROR","service":"payments","message":"Charge 42 failed"}"#,
        );
        store.append_line(
            "worker.log",
            20,
            r#"{"timestamp":"2026-12-14T10:00:03Z","level":"ERROR","service":"payments","message":"Charge 43 failed"}"#,
        );
        store.append_line(
            "api.log",
            13,
            r#"{"timestamp":"2026-12-14T10:00:04Z","level":"WARN","service":"payments","message":"Charge 44 failed"}"#,
        );

        let options = parse_error_message_ranking_options(
            &[
                "--top",
                "1",
                "--query",
                "charge failed",
                "--source",
                "api.log",
                "--service",
                "payments",
                "--level",
                "ERROR",
            ]
            .map(str::to_string),
        )
        .unwrap();
        let report = filtered_error_message_ranking_report(&store, &options);

        assert_eq!(report.total, 2);
        assert_eq!(report.total_entries, 3);
        assert_eq!(report.rankings.len(), 1);
        assert_eq!(report.rankings[0].message, "Charge 41 failed");
        assert_eq!(report.rankings[0].count, 2);
        assert_eq!(report.rankings[0].entries[0].line_number, 10);

        let rendered = render_error_message_ranking(&report);
        assert!(rendered.contains("错误消息排名：2 种消息，3 条错误日志"));
        assert!(rendered.contains("api.log:10"));
        assert!(rendered.contains("logloom context --file 'api.log' --line 10"));
    }

    #[test]
    fn parses_incident_brief_filters_and_aliases() {
        let args = [
            "api.log",
            "worker.log",
            "--关键词",
            "timeout",
            "--级别",
            "ERROR",
            "--起始时间",
            "2026-12-01",
            "--to",
            "2026-12-18",
            "--source",
            "worker.log",
            "--field",
            "service",
            "--value",
            "worker",
            "--输出",
            "brief.md",
        ]
        .map(str::to_string);

        let options = parse_incident_brief_options(&args).unwrap();
        assert_eq!(options.files, ["api.log", "worker.log"]);
        assert_eq!(options.query, "timeout");
        assert_eq!(options.level.as_deref(), Some("ERROR"));
        assert_eq!(options.from.as_deref(), Some("2026-12-01"));
        assert_eq!(options.to.as_deref(), Some("2026-12-18"));
        assert_eq!(options.source.as_deref(), Some("worker.log"));
        assert_eq!(options.field.as_deref(), Some("service"));
        assert_eq!(options.value.as_deref(), Some("worker"));
        assert_eq!(options.output.as_deref(), Some(Path::new("brief.md")));
    }

    #[test]
    fn incident_brief_validates_filter_dependencies_and_time_range() {
        let args = ["--value", "worker"].map(str::to_string);
        assert!(parse_incident_brief_options(&args)
            .unwrap_err()
            .contains("--value 需要同时指定 --field"));

        let args = ["--from", "2026-12-18", "--to", "2026-12-01"].map(str::to_string);
        assert!(parse_incident_brief_options(&args)
            .unwrap_err()
            .contains("--from 不能晚于 --to"));
    }

    #[test]
    fn incident_brief_output_cannot_replace_an_input_file() {
        let error = validate_incident_brief_output_path(
            Path::new("app.log"),
            &["folder/../app.log".to_string()],
        )
        .unwrap_err();
        assert!(error.contains("不能覆盖输入日志文件"));
        assert!(
            validate_incident_brief_output_path(Path::new("brief.md"), &["-".to_string()]).is_ok()
        );
    }

    fn error_summary_test_store() -> LogStore {
        let mut store = LogStore::new();
        for line_number in 1..=4 {
            let (source, raw) = if line_number <= 2 {
                (
                    "/private/logs/api.log",
                    r#"{"level":"ERROR","service":"api","message":"ValueError: password=pass-123 <script>alert(1)</script>"}"#,
                )
            } else {
                (
                    "/private/logs/worker.log",
                    r#"{"level":"ERROR","service":"worker","message":"ValueError: password=pass-123 <script>alert(1)</script>"}"#,
                )
            };
            store.append_line(source, line_number, raw);
        }
        store
    }

    #[test]
    fn parses_error_summary_share_as_an_explicit_option() {
        for format in ["json", "JSON", "html", "HTML"] {
            let args = ["api.log", "--format", format].map(str::to_string);
            let defaults =
                parse_error_summary_options(&args, ErrorSummaryCommand::Summary).unwrap();
            assert!(!defaults.share);
            assert_eq!(defaults.format, Some(format.to_ascii_lowercase()));

            let args = ["--share", "api.log", "--format", format].map(str::to_string);
            let shared = parse_error_summary_options(&args, ErrorSummaryCommand::Summary).unwrap();
            assert!(shared.share);
            assert_eq!(shared.files, ["api.log"]);
            assert_eq!(shared.format, Some(format.to_ascii_lowercase()));
        }

        let help = parse_error_summary_options(
            &["--help", "--share"].map(str::to_string),
            ErrorSummaryCommand::Summary,
        )
        .unwrap();
        assert!(help.help);
    }

    #[test]
    fn error_summary_rejects_markdown_share() {
        for format in ["markdown", " MARKDOWN "] {
            let args = ["api.log", "--format", format].map(str::to_string);
            assert!(parse_error_summary_options(&args, ErrorSummaryCommand::Summary).is_ok());

            let args = ["api.log", "--format", format, "--share"].map(str::to_string);
            let error =
                parse_error_summary_options(&args, ErrorSummaryCommand::Summary).unwrap_err();
            assert!(error.contains("--share 不支持 markdown"));
            assert!(error.contains("--format json --share"));
            assert!(error.contains("--format html"));
        }
    }

    #[test]
    fn error_summary_default_json_preserves_complete_report_and_raw_entries() {
        let store = error_summary_test_store();
        let filter = ErrorGroupFilter::default();
        let rendered = render_error_summary(&store.entries, &filter, "json", false).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();

        assert_eq!(
            value,
            serde_json::to_value(error_group_report(&store.entries, &filter)).unwrap()
        );
        assert_eq!(value["total_entries"], 4);
        assert_eq!(value["total_groups"], 1);
        let group = &value["groups"][0];
        assert_eq!(
            group["entries"],
            serde_json::to_value(&store.entries).unwrap()
        );
        assert_eq!(group["services"], serde_json::json!(["api", "worker"]));
        assert_eq!(group["first_source"], "/private/logs/api.log");
        assert_eq!(group["first_line_number"], 1);
        assert_eq!(group["last_source"], "/private/logs/worker.log");
        assert_eq!(group["last_line_number"], 4);
        assert!(rendered.contains("pass-123"));
        assert!(group.get("samples").is_none());
    }

    #[test]
    fn error_summary_share_json_redacts_and_limits_samples() {
        let store = error_summary_test_store();
        let filter = ErrorGroupFilter {
            level: Some("ERROR".to_string()),
            ..ErrorGroupFilter::default()
        };
        let rendered = render_error_summary(&store.entries, &filter, "json", true).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();

        assert_eq!(value["filter"]["level"], "ERROR");
        assert_eq!(value["total_entries"], 4);
        assert_eq!(value["total_groups"], 1);
        let group = &value["groups"][0];
        assert_eq!(group["count"], 4);
        assert_eq!(group["samples"].as_array().unwrap().len(), 3);
        assert_eq!(group["first_source"], "api.log");
        assert_eq!(group["last_source"], "worker.log");
        assert!(group.get("entries").is_none());
        assert!(rendered.contains("[REDACTED]"));
        for sensitive in ["pass-123", "/private/logs/", "\"raw\"", "\"fields\""] {
            assert!(!rendered.contains(sensitive), "leaked {sensitive}");
        }
    }

    #[test]
    fn error_summary_html_is_always_sanitized() {
        let store = error_summary_test_store();
        let filter = ErrorGroupFilter::default();
        let html = render_error_summary(&store.entries, &filter, "html", false).unwrap();

        assert_eq!(
            html,
            render_error_summary(&store.entries, &filter, "html", true).unwrap()
        );
        assert!(html.contains("lang=\"zh-CN\""));
        assert!(html.contains("[REDACTED]"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(!html.contains("pass-123"));
        assert!(!html.contains("/private/logs/"));
    }

    #[test]
    fn error_summary_markdown_keeps_raw_entries_without_share() {
        let store = error_summary_test_store();
        let markdown = render_error_summary(
            &store.entries,
            &ErrorGroupFilter::default(),
            "markdown",
            false,
        )
        .unwrap();

        assert!(markdown.contains("- 错误条目：4"));
        for entry in &store.entries {
            assert!(markdown.contains(&entry.raw));
            assert!(markdown.contains(&format!("| {} | {} |", entry.source, entry.line_number)));
        }
    }

    #[test]
    fn parses_error_context_options_and_defaults() {
        let defaults = parse_error_context_options(&["api.log".to_string()]).unwrap();
        assert_eq!(defaults.files[0], "api.log");
        assert_eq!(defaults.before, 3);
        assert_eq!(defaults.after, 3);
        assert!(defaults.query.is_empty());
        assert!(defaults.output.is_none());

        let args = [
            "api.log",
            "worker.log",
            "--前",
            "2",
            "--after",
            "4",
            "-q",
            "database",
            "-o",
            "error-context.txt",
        ]
        .map(str::to_string);
        let options = parse_error_context_options(&args).unwrap();
        assert_eq!(options.files, ["api.log", "worker.log"]);
        assert_eq!(options.before, 2);
        assert_eq!(options.after, 4);
        assert_eq!(options.query, "database");
        assert_eq!(
            options.output.as_deref(),
            Some(Path::new("error-context.txt"))
        );

        let chinese_output = parse_error_context_options(&[
            "api.log".to_string(),
            "--输出".to_string(),
            "上下文.txt".to_string(),
        ])
        .unwrap();
        assert_eq!(
            chinese_output.output.as_deref(),
            Some(Path::new("上下文.txt"))
        );

        for option in ["--output", "-o", "--输出"] {
            let args = [option.to_string(), "  ".to_string()];
            assert!(
                parse_error_context_options(&args)
                    .unwrap_err()
                    .contains("需要非空文件路径"),
                "{option}"
            );
        }
    }

    #[test]
    fn error_context_matches_only_error_levels_and_applies_query() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"ERROR","message":"database unavailable"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"fatal","message":"database crashed"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"level":"CRITICAL","message":"database corrupt"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"level":"WARN","message":"database slow"}"#,
        );
        store.append_line(
            "api.log",
            5,
            r#"{"level":"INFO","message":"database ready"}"#,
        );
        store.append_line(
            "api.log",
            6,
            r#"{"level":"ERROR","message":"network unavailable"}"#,
        );

        assert_eq!(error_context_matches(&store, ""), [0, 1, 2, 5]);
        assert_eq!(error_context_matches(&store, "database"), [0, 1, 2]);
    }

    #[test]
    fn parses_error_events_options_and_validates_time_bounds() {
        let defaults = parse_error_events_options(&["api.log".to_string()]).unwrap();
        assert_eq!(defaults.files, ["api.log"]);
        assert!(defaults.query.is_none());
        assert!(defaults.level.is_none());
        assert!(defaults.from.is_none());
        assert!(defaults.to.is_none());
        assert!(!defaults.json);

        let args = [
            "api.log",
            "--query",
            "database timeout",
            "--level",
            "CRITICAL",
            "--from",
            "2026-12-17",
            "--to",
            "2026-12-17T10:00:00Z",
            "--json",
        ]
        .map(str::to_string);
        let options = parse_error_events_options(&args).unwrap();
        assert_eq!(options.query.as_deref(), Some("database timeout"));
        assert_eq!(options.level.as_deref(), Some("CRITICAL"));
        assert_eq!(options.from.as_deref(), Some("2026-12-17"));
        assert_eq!(options.to.as_deref(), Some("2026-12-17T10:00:00Z"));
        assert!(options.json);

        for invalid in [
            vec!["--from".to_string(), "not-a-time".to_string()],
            vec![
                "--from".to_string(),
                "2026-12-18".to_string(),
                "--to".to_string(),
                "2026-12-17".to_string(),
            ],
            vec!["--query".to_string(), "  ".to_string()],
        ] {
            assert!(parse_error_events_options(&invalid).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn error_events_group_stacks_and_filter_standalone_errors() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "2026-12-17T10:00:00Z INFO service started");
        store.append_line(
            "api.log",
            2,
            "2026-12-17T10:00:01Z ERROR standalone database unavailable",
        );
        store.append_line("api.log", 3, "2026-12-17T10:00:02Z INFO separating event");
        store.append_line(
            "api.log",
            4,
            "2026-12-17T10:00:03Z FATAL request failed before traceback",
        );
        store.append_line("api.log", 5, "Traceback (most recent call last):");
        store.append_line("api.log", 6, "  File \"/srv/app.py\", line 2, in run");
        store.append_line("api.log", 7, "ValueError: database value invalid");
        store.append_line("api.log", 8, "2026-12-17T10:00:04Z INFO request completed");

        let all = error_events_from_store(&store, &ErrorEventsOptions::default());
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].kind, "log");
        assert_eq!((all[0].start_line, all[0].end_line), (2, 2));
        assert_eq!(all[1].kind, "stacktrace");
        assert_eq!((all[1].start_line, all[1].end_line), (4, 7));
        assert_eq!(all[1].level, "FATAL");
        assert_eq!(all[1].timestamp.as_deref(), Some("2026-12-17T10:00:03Z"));
        assert!(all[1]
            .raw
            .starts_with("2026-12-17T10:00:03Z FATAL request failed before traceback\n"));
        assert_eq!(
            all[1]
                .raw
                .matches("request failed before traceback")
                .count(),
            1
        );
        assert!(all[1].raw.contains("ValueError: database value invalid"));

        let filtered = error_events_from_store(
            &store,
            &ErrorEventsOptions {
                query: Some("value invalid".to_string()),
                ..ErrorEventsOptions::default()
            },
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].kind, "stacktrace");

        let timed = error_events_from_store(
            &store,
            &ErrorEventsOptions {
                from: Some("2026-12-17T10:00:03Z".to_string()),
                to: Some("2026-12-17T10:00:03Z".to_string()),
                ..ErrorEventsOptions::default()
            },
        );
        assert_eq!(timed.len(), 1);
        assert_eq!(timed[0].kind, "stacktrace");
    }

    #[test]
    fn parses_bookmark_level_options_in_english_and_chinese() {
        let english = vec!["--level".to_string(), "ERROR".to_string()];
        let chinese = vec!["--级别".to_string(), "WARN".to_string()];

        assert_eq!(
            parse_options(&english).unwrap().level.as_deref(),
            Some("ERROR")
        );
        assert_eq!(
            parse_options(&chinese).unwrap().level.as_deref(),
            Some("WARN")
        );
    }

    #[test]
    fn bookmark_json_preserves_source_line_and_raw_log() {
        let bookmark = Bookmark {
            id: "./app.log::42".to_string(),
            source: "./app.log".to_string(),
            line_number: 42,
            timestamp: Some("2026-12-10T10:00:00Z".to_string()),
            level: Some("ERROR".to_string()),
            message: "连接失败".to_string(),
            raw: r#"{"level":"ERROR","message":"连接失败"}"#.to_string(),
            note: "重试后仍失败".to_string(),
            context: Vec::new(),
            updated_at: 1,
        };

        let rendered = render_bookmark_json(&[&bookmark]).unwrap();
        let value: serde_json::Value = serde_json::from_str(&rendered).unwrap();

        assert_eq!(value[0]["source"], "./app.log");
        assert_eq!(value[0]["line_number"], 42);
        assert_eq!(value[0]["raw"], bookmark.raw);
    }

    #[test]
    fn parses_bookmark_output_path_in_english_and_chinese() {
        for option in ["--output", "--输出"] {
            let args = [option, "bookmarks.json"].map(str::to_string);
            assert_eq!(
                parse_options(&args).unwrap().output,
                Some(std::path::PathBuf::from("bookmarks.json"))
            );
        }
    }

    #[test]
    fn bookmark_export_cannot_overwrite_store_or_source_log() {
        let store_path = Path::new("./.logloom-bookmarks.json");
        assert!(validate_bookmark_export_path(
            Path::new(".logloom-bookmarks.json"),
            store_path,
            &[],
        )
        .is_err());

        let bookmark = Bookmark {
            id: "./app.log::42".to_string(),
            source: "./app.log".to_string(),
            line_number: 42,
            timestamp: None,
            level: None,
            message: "failed".to_string(),
            raw: "ERROR failed".to_string(),
            note: String::new(),
            context: Vec::new(),
            updated_at: 1,
        };
        assert!(
            validate_bookmark_export_path(Path::new("app.log"), store_path, &[bookmark],).is_err()
        );
    }

    #[test]
    fn parses_event_timeline_options_and_defaults() {
        let defaults = parse_event_timeline_options(&["api.log".to_string()]).unwrap();
        assert_eq!(defaults.files, ["api.log"]);
        assert_eq!(defaults.window_seconds, 300);
        assert_eq!(defaults.format, None);

        let args = [
            "api.log",
            "worker.log",
            "--窗口",
            "2m",
            "--级别",
            "ERROR",
            "-q",
            "connection timeout",
            "--起始时间",
            "2026-12-10",
            "--结束时间",
            "2026-12-10T23:59:59Z",
            "--format",
            "JSON",
            "--output",
            "timeline.json",
        ]
        .map(str::to_string);
        let options = parse_event_timeline_options(&args).unwrap();

        assert_eq!(options.files, ["api.log", "worker.log"]);
        assert_eq!(options.window_seconds, 120);
        assert_eq!(options.level.as_deref(), Some("ERROR"));
        assert_eq!(options.query, "connection timeout");
        assert_eq!(options.from.as_deref(), Some("2026-12-10"));
        assert_eq!(options.to.as_deref(), Some("2026-12-10T23:59:59Z"));
        assert_eq!(options.format.as_deref(), Some("json"));
        assert_eq!(options.output.as_deref(), Some(Path::new("timeline.json")));
    }

    #[test]
    fn event_timeline_parser_rejects_invalid_options() {
        for args in [
            vec!["--window".to_string(), "0s".to_string()],
            vec!["--level".to_string(), " ".to_string()],
            vec!["--format".to_string(), "csv".to_string()],
            vec![
                "--format".to_string(),
                "markdown".to_string(),
                "--json".to_string(),
            ],
            vec!["--from".to_string(), "not-a-time".to_string()],
            vec![
                "--from".to_string(),
                "2026-12-11".to_string(),
                "--to".to_string(),
                "2026-12-10".to_string(),
            ],
            vec!["--unknown".to_string()],
            vec!["--output".to_string()],
        ] {
            assert!(parse_event_timeline_options(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn event_timeline_output_cannot_overwrite_an_input_log() {
        let inputs = vec!["./logs/../api.log".to_string(), "-".to_string()];
        assert!(validate_event_timeline_output_path(Path::new("api.log"), &inputs, None).is_err());
        assert!(
            validate_event_timeline_output_path(Path::new("timeline.json"), &inputs, None).is_ok()
        );
    }

    #[test]
    fn event_timeline_output_cannot_overwrite_bookmark_store() {
        let inputs = vec!["api.log".to_string()];
        let bookmarks_path = Path::new(".logloom-bookmarks.json");
        assert!(validate_event_timeline_output_path(
            Path::new(".logloom-bookmarks.json"),
            &inputs,
            Some(bookmarks_path),
        )
        .is_err());
        assert!(validate_event_timeline_output_path(
            Path::new("timeline.json"),
            &inputs,
            Some(bookmarks_path),
        )
        .is_ok());
    }

    #[test]
    fn parses_time_bucket_summary_options_and_defaults() {
        let defaults = parse_time_bucket_summary_options(&["api.log".to_string()]).unwrap();
        assert_eq!(defaults.files, ["api.log"]);
        assert_eq!(defaults.window_seconds, 3_600);
        assert_eq!(defaults.format, None);
        assert_eq!(defaults.output, None);

        let args = [
            "api.log",
            "worker.log",
            "-",
            "--窗口",
            "15m",
            "--format",
            "JSON",
            "--输出",
            "summary.json",
        ]
        .map(str::to_string);
        let options = parse_time_bucket_summary_options(&args).unwrap();
        assert_eq!(options.files, ["api.log", "worker.log", "-"]);
        assert_eq!(options.window_seconds, 900);
        assert_eq!(options.format.as_deref(), Some("json"));
        assert_eq!(options.output.as_deref(), Some(Path::new("summary.json")));

        let json_alias =
            parse_time_bucket_summary_options(&["api.log", "--json"].map(str::to_string)).unwrap();
        assert_eq!(json_alias.format.as_deref(), Some("json"));
    }

    #[test]
    fn time_bucket_summary_parser_rejects_invalid_options() {
        for args in [
            vec!["--window".to_string()],
            vec!["--window".to_string(), "0s".to_string()],
            vec!["--window".to_string(), "2weeks".to_string()],
            vec!["--format".to_string()],
            vec!["--format".to_string(), "csv".to_string()],
            vec![
                "--format".to_string(),
                "table".to_string(),
                "--json".to_string(),
            ],
            vec!["--output".to_string()],
            vec!["--output".to_string(), " ".to_string()],
            vec![
                "--output".to_string(),
                "first.json".to_string(),
                "--output".to_string(),
                "second.json".to_string(),
            ],
            vec!["--unknown".to_string()],
        ] {
            assert!(
                parse_time_bucket_summary_options(&args).is_err(),
                "{args:?}"
            );
        }
    }

    #[test]
    fn time_bucket_summary_command_requires_an_input_file() {
        let error = try_run(&["time-bucket-summary".to_string()]).unwrap_err();
        assert!(error.contains("至少需要一个日志文件"));
    }

    #[test]
    fn time_bucket_summary_table_renders_counts_and_error_peak() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-22T10:01:00Z","level":"critical","message":"failed"}"#,
        );
        store.append_line("api.log", 2, "untimestamped message");
        let summary = build_time_bucket_summary(&store.entries, 3_600).unwrap();

        let table = render_time_bucket_summary_table(&summary);
        assert!(table.contains("输入记录：2 条 | 有效时间戳：1 条 | 无有效时间戳：1 条"));
        assert!(table.contains(
            "[2026-12-22T10:00:00.000Z, 2026-12-22T11:00:00.000Z) | 1 | CRITICAL=1 | 0 | 1"
        ));
        assert!(table
            .contains("错误峰值：[2026-12-22T10:00:00.000Z, 2026-12-22T11:00:00.000Z)，1 条错误"));
    }

    #[test]
    fn time_bucket_summary_output_cannot_overwrite_an_input_log() {
        let inputs = vec!["./logs/../api.log".to_string(), "-".to_string()];
        assert!(validate_time_bucket_summary_output_path(Path::new("api.log"), &inputs).is_err());
        assert!(
            validate_time_bucket_summary_output_path(Path::new("summary.json"), &inputs).is_ok()
        );
    }

    #[test]
    fn parses_error_timeline_options_and_defaults() {
        let defaults = parse_error_timeline_options(&["api.log".to_string()]).unwrap();
        assert_eq!(defaults.files, ["api.log"]);
        assert_eq!(defaults.window_seconds, 300);
        assert_eq!(defaults.format, None);
        assert_eq!(defaults.output, None);

        let args = [
            "api.log",
            "worker.log",
            "--窗口",
            "2m",
            "--来源",
            "api.log",
            "--service",
            "api",
            "--级别",
            "fatal",
            "--from",
            "2026-12-10T10:00:00Z",
            "--to",
            "2026-12-10T11:00:00Z",
            "--format",
            "JSON",
            "--输出",
            "timeline.json",
        ]
        .map(str::to_string);
        let options = parse_error_timeline_options(&args).unwrap();

        assert_eq!(options.files, ["api.log", "worker.log"]);
        assert_eq!(options.window_seconds, 120);
        assert_eq!(options.source.as_deref(), Some("api.log"));
        assert_eq!(options.service.as_deref(), Some("api"));
        assert_eq!(options.level.as_deref(), Some("fatal"));
        assert_eq!(options.from.as_deref(), Some("2026-12-10T10:00:00Z"));
        assert_eq!(options.to.as_deref(), Some("2026-12-10T11:00:00Z"));
        assert_eq!(options.format.as_deref(), Some("json"));
        assert_eq!(options.output.as_deref(), Some(Path::new("timeline.json")));

        let json_alias =
            parse_error_timeline_options(&["api.log", "--json"].map(str::to_string)).unwrap();
        assert_eq!(json_alias.format.as_deref(), Some("json"));
    }

    #[test]
    fn error_timeline_parser_rejects_invalid_options() {
        for args in [
            vec!["--window".to_string(), "0s".to_string()],
            vec!["--source".to_string(), " ".to_string()],
            vec!["--service".to_string(), " ".to_string()],
            vec!["--level".to_string(), " ".to_string()],
            vec!["--format".to_string(), "csv".to_string()],
            vec![
                "--format".to_string(),
                "markdown".to_string(),
                "--json".to_string(),
            ],
            vec!["--from".to_string(), "not-a-time".to_string()],
            vec![
                "--from".to_string(),
                "2026-12-11".to_string(),
                "--to".to_string(),
                "2026-12-10".to_string(),
            ],
            vec!["--unknown".to_string()],
            vec!["--output".to_string()],
        ] {
            assert!(parse_error_timeline_options(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn error_timeline_output_cannot_overwrite_an_input_log() {
        let inputs = vec!["./logs/../api.log".to_string(), "-".to_string()];
        assert!(validate_error_timeline_output_path(Path::new("api.log"), &inputs).is_err());
        assert!(validate_error_timeline_output_path(Path::new("timeline.json"), &inputs).is_ok());
    }

    #[test]
    fn error_context_output_cannot_overwrite_an_input_log() {
        let inputs = vec!["./logs/../api.log".to_string(), "-".to_string()];
        assert!(validate_error_context_output_path(Path::new("api.log"), &inputs).is_err());
        assert!(validate_error_context_output_path(Path::new("-"), &inputs).is_ok());
        assert!(validate_error_context_output_path(Path::new("context.txt"), &inputs).is_ok());
    }

    #[test]
    fn error_trend_top_defaults_to_five_and_accepts_an_override() {
        let defaults = parse_error_trend_options(&["api.log".to_string()]).unwrap();
        assert_eq!(defaults.top, 5);

        let options =
            parse_error_trend_options(&["api.log", "--top", "12"].map(str::to_string)).unwrap();
        assert_eq!(options.top, 12);
    }

    #[test]
    fn error_peaks_parser_accepts_supported_granularities() {
        let defaults = parse_error_peaks_options(&["worker.log".to_string()]).unwrap();
        assert_eq!(defaults.files, ["worker.log"]);
        assert_eq!(defaults.granularity, ErrorPeakGranularity::OneMinute);

        let options =
            parse_error_peaks_options(&["worker.log", "--粒度", "5m"].map(str::to_string)).unwrap();
        assert_eq!(options.files, ["worker.log"]);
        assert_eq!(options.granularity, ErrorPeakGranularity::FiveMinutes);

        let options =
            parse_error_peaks_options(&["api.log", "--window", "1m"].map(str::to_string)).unwrap();
        assert_eq!(options.files, ["api.log"]);
        assert_eq!(options.granularity, ErrorPeakGranularity::OneMinute);

        let options =
            parse_error_peaks_options(&["api.log", "--窗口", "5m"].map(str::to_string)).unwrap();
        assert_eq!(options.granularity, ErrorPeakGranularity::FiveMinutes);
    }

    #[test]
    fn error_peaks_parser_rejects_stdin() {
        let error = parse_error_peaks_options(&["-", "--granularity", "1m"].map(str::to_string))
            .unwrap_err();
        assert!(error.contains("不支持标准输入"));
    }

    #[test]
    fn error_peaks_parser_rejects_missing_or_invalid_granularity_and_ranges() {
        for args in [
            vec!["api.log".to_string(), "--granularity".to_string()],
            vec![
                "api.log".to_string(),
                "--granularity".to_string(),
                "15m".to_string(),
            ],
            vec![
                "api.log".to_string(),
                "--unknown".to_string(),
                "--granularity".to_string(),
                "5m".to_string(),
            ],
            vec!["api.log".to_string(), "--from".to_string()],
            vec![
                "api.log".to_string(),
                "--from".to_string(),
                "not-a-time".to_string(),
            ],
            vec![
                "api.log".to_string(),
                "--from".to_string(),
                "2024-01-02".to_string(),
                "--to".to_string(),
                "2024-01-01".to_string(),
            ],
        ] {
            assert!(parse_error_peaks_options(&args).is_err(), "{args:?}");
        }

        let valid_range = parse_error_peaks_options(
            &[
                "api.log",
                "--from",
                "2024-01-01T10:00:00Z",
                "--to",
                "2024-01-01T11:00:00Z",
            ]
            .map(str::to_string),
        )
        .unwrap();
        assert_eq!(valid_range.from.as_deref(), Some("2024-01-01T10:00:00Z"));
        assert_eq!(valid_range.to.as_deref(), Some("2024-01-01T11:00:00Z"));
    }

    #[test]
    fn time_bucket_summary_parser_defaults_window_and_accepts_localized_options() {
        let defaults = parse_time_bucket_summary_options(&["api.log".to_string()]).unwrap();
        assert_eq!(defaults.files, ["api.log"]);
        assert_eq!(defaults.window_seconds, 3_600);
        assert_eq!(defaults.format, None);

        let options = parse_time_bucket_summary_options(
            &[
                "worker.log",
                "--窗口",
                "30m",
                "--格式",
                "JSON",
                "--输出",
                "summary.json",
            ]
            .map(str::to_string),
        )
        .unwrap();
        assert_eq!(options.files, ["worker.log"]);
        assert_eq!(options.window_seconds, 1_800);
        assert_eq!(options.format.as_deref(), Some("json"));
        assert_eq!(options.output.as_deref(), Some(Path::new("summary.json")));
    }

    #[test]
    fn time_bucket_summary_parser_rejects_conflicting_formats() {
        let args = ["--json", "--format", "table"].map(str::to_string);
        assert!(parse_time_bucket_summary_options(&args)
            .unwrap_err()
            .contains("输出格式冲突"));
    }

    #[test]
    fn time_bucket_summary_table_renders_bucket_fields_and_empty_timestamp_notice() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2024-01-01T00:00:00Z","level":"ERROR","message":"failed"}"#,
        );
        store.append_line("api.log", 2, "no timestamp");
        let summary = build_time_bucket_summary(&store.entries, 60).unwrap();
        let table = render_time_bucket_summary_table(&summary);
        assert!(table.contains("UTC 起止区间 | 总数 | 各级别计数 | 未知级别 | 错误数"));
        assert!(table.contains("ERROR=1"));
        assert!(table.contains("错误峰值："));

        let empty = build_time_bucket_summary(&[], 60).unwrap();
        assert!(render_time_bucket_summary_table(&empty)
            .contains("没有可汇总的时间区间：未发现可解析的日志时间戳。"));
    }

    #[test]
    fn time_bucket_summary_english_and_chinese_commands_return_as_handled() {
        let directory = request_timeline_test_directory("time-bucket-summary-cli");
        let input = directory.join("app.jsonl");
        std::fs::write(
            &input,
            "{\"timestamp\":\"2024-01-01T00:00:00Z\",\"level\":\"ERROR\",\"message\":\"failed\"}\n",
        )
        .unwrap();

        let english_output = directory.join("summary.json");
        let english_args = [
            "time-bucket-summary".to_string(),
            input.to_string_lossy().into_owned(),
            "--json".to_string(),
            "--output".to_string(),
            english_output.to_string_lossy().into_owned(),
        ];
        assert!(try_run(&english_args).unwrap());
        let json = std::fs::read_to_string(&english_output).unwrap();
        assert!(json.contains("\"window_seconds\": 3600"));

        let chinese_output = directory.join("summary.txt");
        let chinese_args = [
            "时间区间汇总".to_string(),
            input.to_string_lossy().into_owned(),
            "--窗口".to_string(),
            "1m".to_string(),
            "--输出".to_string(),
            chinese_output.to_string_lossy().into_owned(),
        ];
        assert!(try_run(&chinese_args).unwrap());
        let table = std::fs::read_to_string(&chinese_output).unwrap();
        assert!(table.contains("时间区间汇总（窗口：60 秒）"));
        assert!(table.contains("ERROR=1"));

        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn error_peaks_render_all_buckets_in_rank_order_with_utc_locations() {
        let mut store = LogStore::new();
        store.append_line(
            "later.log",
            7,
            r#"{"timestamp":"2024-01-01T00:05:00Z","level":"ERROR","message":"later"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2024-01-01T00:00:10Z","level":"FATAL","message":"first"}"#,
        );
        store.append_line(
            "worker.log",
            11,
            r#"{"timestamp":"2024-01-01T00:00:30Z","level":"CRITICAL","message":"second"}"#,
        );

        let peaks = build_error_peaks(&store.entries, ErrorPeakGranularity::FiveMinutes);
        let rendered = render_error_peaks(&peaks, None, None);

        assert!(rendered.starts_with(
            "统计时间范围：全部时间（未指定时间边界）\n统计口径：仅统计解析出的 ERROR、FATAL、CRITICAL；有效时间按包含边界筛选，无有效时间错误始终单独计数。\n错误记录总数：3\n有效时间错误记录：3\n无有效时间错误记录：0\n错误高峰（5m，UTC 固定窗口）：\n"
        ));
        assert!(rendered.contains(
            "2024-01-01T00:00:00Z | 2 条 | 代表来源：api.log:3\n代表日志：{\"timestamp\":\"2024-01-01T00:00:10Z\",\"level\":\"FATAL\",\"message\":\"first\"}\n上下文命令：logloom context --file 'api.log' --line 3\n2024-01-01T00:05:00Z | 1 条 | 代表来源：later.log:7\n"
        ));
        assert!(rendered.contains("logloom context --file 'later.log' --line 7"));
    }

    #[test]
    fn error_peaks_filter_includes_the_full_date_and_counts_untimestamped_errors() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2024-01-01T00:00:00Z","level":"ERROR","message":"first"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2024-01-01T23:59:59.999Z","level":"ERROR","message":"last"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2024-01-02T00:00:00Z","level":"ERROR","message":"outside"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"level":"ERROR","message":"unknown time"}"#,
        );

        let options = parse_error_peaks_options(
            &["api.log", "--from", "2024-01-01", "--to", "2024-01-01"].map(str::to_string),
        )
        .unwrap();
        let peaks = error_peaks_for_options(&store.entries, &options);

        assert_eq!(peaks.total_error_count, 3);
        assert_eq!(peaks.timestamped_error_count, 2);
        assert_eq!(peaks.untimestamped_error_count, 1);
    }

    #[test]
    fn error_peaks_to_minute_includes_the_entire_minute() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2024-01-01T10:30:00Z","level":"ERROR","message":"first"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2024-01-01T10:30:59.999Z","level":"ERROR","message":"last"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2024-01-01T10:31:00Z","level":"ERROR","message":"outside"}"#,
        );

        let options =
            parse_error_peaks_options(&["api.log", "--to", "2024-01-01T10:30"].map(str::to_string))
                .unwrap();
        let peaks = error_peaks_for_options(&store.entries, &options);

        assert_eq!(peaks.total_error_count, 2);
        assert_eq!(peaks.timestamped_error_count, 2);
        assert_eq!(peaks.untimestamped_error_count, 0);
    }

    #[test]
    fn error_timeline_markdown_and_json_preserve_record_location_and_raw_log() {
        let raw = r#"{"timestamp":"2024-01-01T00:00:10Z","level":"ERROR","message":"database unavailable"}"#;
        let mut store = LogStore::new();
        store.append_line("api.log", 17, raw);
        let filter = ErrorTimelineFilter {
            window_seconds: 300,
            ..ErrorTimelineFilter::default()
        };
        let timeline = build_error_timeline(&store.entries, &filter).unwrap();

        let json = serde_json::to_string_pretty(&timeline).unwrap();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        let record = &value["buckets"][0]["records"][0];
        assert_eq!(record["source"], "api.log");
        assert_eq!(record["line_number"], 17);
        assert_eq!(record["raw"], raw);
        assert_eq!(record["timestamp"], 1_704_067_210.0);
        assert_eq!(value["buckets"][0]["bucket_start"], 1_704_067_200.0);

        let markdown = render_error_timeline_markdown(&timeline, &filter);
        assert!(markdown.contains("| api.log | 17 |"));
        assert!(markdown.contains(raw));
        assert!(markdown
            .contains("- 错误峰值：[2024-01-01T00:00:00.000Z, 2024-01-01T00:05:00.000Z)（1 条）"));
        assert!(markdown.contains("| 时间戳（UTC） |"));
        assert!(markdown.contains("| 2024-01-01T00:00:10.000Z | ERROR |"));
    }

    #[test]
    fn error_timeline_timestamps_are_readable_utc() {
        for (input, expected) in [
            ("0", "1970-01-01T00:00:00.000Z"),
            ("-0.125", "1969-12-31T23:59:59.875Z"),
            ("0.9996", "1970-01-01T00:00:01.000Z"),
            ("0000-01-01", "0000-01-01T00:00:00.000Z"),
            ("1900-03-01", "1900-03-01T00:00:00.000Z"),
            ("2000-02-29", "2000-02-29T00:00:00.000Z"),
            ("2024-01-01T00:00:10.123Z", "2024-01-01T00:00:10.123Z"),
            ("2024-01-01T00:00:00+02:00", "2023-12-31T22:00:00.000Z"),
            ("9999-12-31T23:59:59.999Z", "9999-12-31T23:59:59.999Z"),
        ] {
            let timestamp = logloom::time_navigation::parse_timestamp(input).unwrap();
            assert_eq!(
                format_error_timeline_timestamp(timestamp),
                expected,
                "{input}"
            );
        }
        assert_eq!(
            format_error_timeline_timestamp(1.0e16),
            "10000000000000000.000 Unix 秒"
        );
    }

    #[test]
    fn parses_diagnostic_export_filters_and_context_window() {
        let args = [
            "api.log",
            "worker.log",
            "--output",
            "incident.md",
            "--query",
            "connection timeout",
            "--level",
            "ERROR",
            "--from",
            "2026-12-10",
            "--to",
            "2026-12-10T23:59:59Z",
            "--before",
            "5",
            "--after",
            "2",
        ]
        .map(str::to_string);

        let options = parse_diagnostic_export_options(&args).unwrap();
        assert_eq!(options.files, ["api.log", "worker.log"]);
        assert_eq!(
            options.output.unwrap(),
            std::path::PathBuf::from("incident.md")
        );
        assert_eq!(options.query, "connection timeout");
        assert_eq!(options.level.as_deref(), Some("ERROR"));
        assert_eq!(options.from.as_deref(), Some("2026-12-10"));
        assert_eq!(options.to.as_deref(), Some("2026-12-10T23:59:59Z"));
        assert_eq!((options.before, options.after), (5, 2));
    }

    #[test]
    fn diagnostic_export_parser_rejects_invalid_ranges_and_context_counts() {
        let invalid_range = [
            "api.log",
            "--output",
            "incident.md",
            "--from",
            "2026-12-11",
            "--to",
            "2026-12-10",
        ]
        .map(str::to_string);
        assert!(parse_diagnostic_export_options(&invalid_range)
            .unwrap_err()
            .contains("--from 不能晚于 --to"));

        let invalid_context = ["api.log", "--before", "-1"].map(str::to_string);
        assert!(parse_diagnostic_export_options(&invalid_context)
            .unwrap_err()
            .contains("需要非负整数"));
    }

    #[test]
    fn filtered_log_export_help_does_not_require_format() {
        let args = ["--help"].map(str::to_string);

        let options = parse_filtered_log_export_options(&args).unwrap();
        assert!(options.help);
        assert!(options.format.is_none());
    }

    #[test]
    fn parses_filtered_log_export_field_filter_with_other_filters() {
        let args = [
            "api.log",
            "--format",
            "jsonl",
            "--output",
            "filtered.jsonl",
            "--query",
            "login failed",
            "--level",
            "ERROR",
            "--from",
            "2026-12-10",
            "--to",
            "2026-12-12",
            "--source",
            "api.log",
            "--field",
            "user",
            "--value",
            "alice",
        ]
        .map(str::to_string);

        let options = parse_filtered_log_export_options(&args).unwrap();
        assert_eq!(options.files, ["api.log"]);
        assert_eq!(options.format.as_deref(), Some("jsonl"));
        assert_eq!(options.output.as_deref(), Some(Path::new("filtered.jsonl")));
        assert_eq!(options.query, "login failed");
        assert_eq!(options.level.as_deref(), Some("ERROR"));
        assert_eq!(options.from.as_deref(), Some("2026-12-10"));
        assert_eq!(options.to.as_deref(), Some("2026-12-12"));
        assert_eq!(options.source.as_deref(), Some("api.log"));
        assert_eq!(options.field.as_deref(), Some("user"));
        assert_eq!(options.value.as_deref(), Some("alice"));
    }

    #[test]
    fn filtered_log_export_rejects_value_without_field() {
        let args = ["--format", "csv", "--value", "alice"].map(str::to_string);

        assert!(parse_filtered_log_export_options(&args)
            .unwrap_err()
            .contains("--value 需要同时指定 --field"));
    }

    #[test]
    fn filtered_log_export_preserves_input_when_output_aliases_it() {
        let unique_id = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "logloom-export-input-protection-{}-{unique_id}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).unwrap();
        let input = directory.join("input.jsonl");
        let original = "{\"timestamp\":\"2026-12-16T10:00:00Z\",\"message\":\"keep original\"}\n";
        std::fs::write(&input, original).unwrap();
        let mut outputs = vec![input.clone()];
        outputs.push(directory.join(".").join("input.jsonl"));
        #[cfg(unix)]
        {
            let symbolic_link = directory.join("symbolic-link.jsonl");
            std::os::unix::fs::symlink(&input, &symbolic_link).unwrap();
            outputs.push(symbolic_link);
            let hard_link = directory.join("hard-link.jsonl");
            std::fs::hard_link(&input, &hard_link).unwrap();
            outputs.push(hard_link);
        }

        for output in outputs {
            let args = vec![
                input.to_string_lossy().into_owned(),
                "--format".to_string(),
                "jsonl".to_string(),
                "--output".to_string(),
                output.to_string_lossy().into_owned(),
            ];
            let error = run_filtered_log_export(&args).unwrap_err();
            assert!(error.contains("不能覆盖输入日志文件"), "{error}");
            assert_eq!(std::fs::read_to_string(&input).unwrap(), original);
        }
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn parses_field_stats_options_and_defaults_to_json_stdout() {
        let defaults =
            parse_field_stats_options(&["api.log", "--field", "status"].map(str::to_string))
                .unwrap();
        assert_eq!(defaults.files, ["api.log"]);
        assert_eq!(defaults.field.as_deref(), Some("status"));
        assert_eq!(defaults.format, "json");
        assert!(defaults.output.is_none());

        let args = [
            "api.log",
            "worker.log",
            "--字段",
            "service",
            "--值",
            "api",
            "--来源",
            "api.log",
            "--起始时间",
            "2026-12-10",
            "--结束时间",
            "2026-12-10T23:59:59Z",
            "--format",
            "csv",
            "--输出",
            "stats.csv",
        ]
        .map(str::to_string);
        let options = parse_field_stats_options(&args).unwrap();
        assert_eq!(options.files, ["api.log", "worker.log"]);
        assert_eq!(options.field.as_deref(), Some("service"));
        assert_eq!(options.value.as_deref(), Some("api"));
        assert_eq!(options.source.as_deref(), Some("api.log"));
        assert_eq!(options.from.as_deref(), Some("2026-12-10"));
        assert_eq!(options.to.as_deref(), Some("2026-12-10T23:59:59Z"));
        assert_eq!(options.format, "csv");
        assert_eq!(options.output.as_deref(), Some(Path::new("stats.csv")));
    }

    #[test]
    fn field_stats_parser_rejects_missing_fields_and_invalid_filters() {
        for args in [
            vec!["api.log".to_string()],
            vec![
                "api.log".to_string(),
                "--value".to_string(),
                "x".to_string(),
            ],
            vec![
                "api.log".to_string(),
                "--field".to_string(),
                "status".to_string(),
                "--from".to_string(),
                "not-a-time".to_string(),
            ],
            vec![
                "api.log".to_string(),
                "--field".to_string(),
                "status".to_string(),
                "--from".to_string(),
                "2026-12-11".to_string(),
                "--to".to_string(),
                "2026-12-10".to_string(),
            ],
            vec![
                "api.log".to_string(),
                "--field".to_string(),
                "status".to_string(),
                "--format".to_string(),
                "jsonl".to_string(),
            ],
        ] {
            assert!(parse_field_stats_options(&args).is_err(), "{args:?}");
        }

        assert!(
            parse_field_stats_options(&["--help".to_string()])
                .unwrap()
                .help
        );
    }

    #[test]
    fn field_stats_json_and_csv_export_counts_shares_and_source_locations() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            4,
            r#"{"timestamp":"2026-12-16T10:00:00Z","service":"api, \"primary\""}"#,
        );
        store.append_line(
            "worker.log",
            9,
            r#"{"timestamp":"2026-12-16T10:01:00Z","service":"worker"}"#,
        );
        store.append_line(
            "api.log",
            6,
            r#"{"timestamp":"2026-12-16T10:02:00Z","service":"api, \"primary\""}"#,
        );
        let report = field_stats_report(
            &store.entries,
            &FieldStatsFilter {
                field: "service".to_string(),
                ..FieldStatsFilter::default()
            },
        );

        let json: serde_json::Value =
            serde_json::from_str(&render_field_stats_json(&report).unwrap()).unwrap();
        assert_eq!(json["total_entries"], 3);
        assert_eq!(json["total_groups"], 2);
        assert_eq!(json["recognized"], true);
        assert_eq!(json["groups"][0]["value"], "api, \"primary\"");
        assert_eq!(json["groups"][0]["count"], 2);
        assert!((json["groups"][0]["share_percent"].as_f64().unwrap() - 200.0 / 3.0).abs() < 1e-10);
        assert_eq!(json["groups"][0]["first_source"], "api.log");
        assert_eq!(json["groups"][0]["first_line_number"], 4);
        assert_eq!(json["groups"][0]["last_line_number"], 6);
        assert!(json["groups"][0].get("entries").is_none());

        let csv = render_field_stats_csv(&report);
        assert!(csv.starts_with("field,value,count,share_percent,first_id,first_timestamp,first_source,first_line_number,last_id,last_timestamp,last_source,last_line_number\n"));
        assert!(csv.contains("\"api, \"\"primary\"\"\",2,66.66666666666667"));
        assert!(csv.contains(",api.log,4,"));
        assert!(csv.contains(",api.log,6\n"));
    }

    #[test]
    fn field_stats_output_cannot_overwrite_an_input_log() {
        let inputs = vec!["./logs/../api.log".to_string(), "-".to_string()];
        assert!(validate_field_stats_output_path(Path::new("api.log"), &inputs).is_err());
        assert!(validate_field_stats_output_path(Path::new("stats.json"), &inputs).is_ok());
    }

    #[test]
    fn parses_saved_search_filter_options() {
        let args = [
            "nightly errors",
            "--query",
            "connection timeout",
            "--level",
            "ERROR",
            "--source",
            "api.log",
            "--from",
            "2026-12-01",
            "--to",
            "2026-12-15T23:59:59Z",
            "--field",
            "user",
            "--value",
            "admin",
            "--store",
            "searches.json",
        ]
        .map(str::to_string);

        let options = parse_saved_search_options(&args).unwrap();
        assert_eq!(options.positional, ["nightly errors"]);
        assert_eq!(options.query.as_deref(), Some("connection timeout"));
        assert_eq!(options.level.as_deref(), Some("ERROR"));
        assert_eq!(options.source.as_deref(), Some("api.log"));
        assert_eq!(options.from.as_deref(), Some("2026-12-01"));
        assert_eq!(options.to.as_deref(), Some("2026-12-15T23:59:59Z"));
        assert_eq!(options.field.as_deref(), Some("user"));
        assert_eq!(options.value.as_deref(), Some("admin"));
        assert_eq!(
            options.store_path,
            Some(std::path::PathBuf::from("searches.json"))
        );
        assert!(options.has_filters());
    }

    #[test]
    fn parses_saved_search_chinese_filter_aliases() {
        let args = [
            "--关键词",
            "连接失败",
            "--级别",
            "WARN",
            "--来源",
            "worker.log",
            "--起始时间",
            "2026-12-01",
            "--结束时间",
            "2026-12-15",
            "--字段",
            "request_id",
            "--字段值",
            "req-42",
            "--存储",
            "saved.json",
        ]
        .map(str::to_string);

        let options = parse_saved_search_options(&args).unwrap();
        assert_eq!(options.query.as_deref(), Some("连接失败"));
        assert_eq!(options.level.as_deref(), Some("WARN"));
        assert_eq!(options.source.as_deref(), Some("worker.log"));
        assert_eq!(options.from.as_deref(), Some("2026-12-01"));
        assert_eq!(options.to.as_deref(), Some("2026-12-15"));
        assert_eq!(options.field.as_deref(), Some("request_id"));
        assert_eq!(options.value.as_deref(), Some("req-42"));
        assert_eq!(
            options.store_path,
            Some(std::path::PathBuf::from("saved.json"))
        );
    }

    #[test]
    fn saved_search_parser_rejects_missing_values_and_unknown_options() {
        let missing_value = ["--from"].map(str::to_string);
        assert!(parse_saved_search_options(&missing_value)
            .unwrap_err()
            .contains("选项 --from 需要一个值"));

        let unknown_option = ["--since", "2026-12-01"].map(str::to_string);
        assert!(parse_saved_search_options(&unknown_option)
            .unwrap_err()
            .contains("未知已保存搜索选项：--since"));

        let value_without_field = ["--value", "admin"].map(str::to_string);
        assert!(parse_saved_search_options(&value_without_field)
            .unwrap_err()
            .contains("--value 需要同时指定非空的 --field"));

        let inverted_date_range =
            ["--from", "2026-12-16", "--to", "2026-12-15"].map(str::to_string);
        assert!(parse_saved_search_options(&inverted_date_range)
            .unwrap_err()
            .contains("--from 不能晚于 --to"));
    }
}
