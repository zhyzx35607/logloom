use logloom::{LogStore, SearchFilter};
use serde::Serialize;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

type SharedState = Arc<RwLock<AppState>>;

struct AppState {
    store: LogStore,
    sources: Vec<String>,
}

struct Options {
    paths: Vec<String>,
    no_open: bool,
    check: bool,
    follow: bool,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("错误：{error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let options = parse_options()?;
    if options.paths.is_empty() {
        print_help();
        return Ok(());
    }

    let mut store = LogStore::new();
    let mut sources = Vec::new();
    let mut file_paths = Vec::new();
    let mut loaded_files = HashSet::new();
    let mut stdin_seen = false;
    for source in &options.paths {
        if source == "-" {
            if stdin_seen {
                continue;
            }
            stdin_seen = true;
            sources.push("stdin".to_string());
            if options.check {
                store
                    .load_reader(BufReader::new(io::stdin().lock()), "stdin")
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
            file_paths.push(TailSource {
                path,
                source,
                offset: snapshot_len,
                line_number,
                pending: Vec::new(),
            });
        }
    }

    if options.check {
        check_store(&store)?;
        return Ok(());
    }

    let state = Arc::new(RwLock::new(AppState { store, sources }));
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

    start_file_tailers(file_paths, Arc::clone(&state));
    if stdin_seen {
        start_stdin_reader(Arc::clone(&state));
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
    let mut options = Options {
        paths: Vec::new(),
        no_open: false,
        check: false,
        follow: false,
    };
    for argument in env::args().skip(1) {
        match argument.as_str() {
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--no-open" => options.no_open = true,
            "--check" => options.check = true,
            "--follow" => options.follow = true,
            "-" => options.paths.push(argument),
            _ if argument.starts_with('-') => {
                return Err(format!(
                    "未知选项：{argument}\n运行 `logloom --help` 查看用法"
                ));
            }
            _ => options.paths.push(argument),
        }
    }
    Ok(options)
}

fn print_help() {
    println!(
        "logloom — 本地日志快速排查工作台\n\n用法：\n  logloom <文件> [文件...] [选项]\n  命令 | logloom - [选项]\n  logloom --follow <文件> [文件...]\n\n选项：\n  --follow   启动后自动进入实时跟随模式\n  --no-open  启动本地工作台但不自动打开浏览器\n  --check    加载日志并验证索引、搜索和筛选后退出\n  -h, --help 显示此帮助\n\n示例：\n  logloom app.log\n  logloom --follow app.log worker.log"
    );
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

    println!(
        "检查通过：读取 {} 条日志，索引、搜索与筛选正常。",
        store.entries.len()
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

fn start_file_tailers(mut tailers: Vec<TailSource>, state: SharedState) {
    if tailers.is_empty() {
        return;
    }
    thread::spawn(move || loop {
        for tailer in &mut tailers {
            read_appended_lines(tailer, &state);
        }
        thread::sleep(Duration::from_millis(400));
    });
}

struct TailSource {
    path: PathBuf,
    source: String,
    offset: u64,
    line_number: usize,
    pending: Vec<u8>,
}

fn read_appended_lines(tailer: &mut TailSource, state: &SharedState) {
    let Ok(metadata) = fs::metadata(&tailer.path) else {
        return;
    };
    if metadata.len() < tailer.offset {
        tailer.offset = 0;
        tailer.line_number = 0;
        tailer.pending.clear();
    }
    let Ok(mut file) = File::open(&tailer.path) else {
        return;
    };
    if file.seek(SeekFrom::Start(tailer.offset)).is_err() {
        return;
    }
    let mut appended = Vec::new();
    if file.read_to_end(&mut appended).is_err() {
        return;
    }
    tailer.offset += appended.len() as u64;
    tailer.pending.extend(appended);

    let mut consumed = 0;
    for end in 0..tailer.pending.len() {
        if tailer.pending[end] == b'\n' {
            let mut line = String::from_utf8_lossy(&tailer.pending[consumed..end]).into_owned();
            if line.ends_with('\r') {
                line.pop();
            }
            tailer.line_number += 1;
            state.write().unwrap().store.append_line(
                tailer.source.clone(),
                tailer.line_number,
                line,
            );
            consumed = end + 1;
        }
    }
    if consumed > 0 {
        tailer.pending.drain(..consumed);
    }
}

fn start_stdin_reader(state: SharedState) {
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
                        .append_line("stdin", line_number, line.clone());
                }
            }
        }
    });
}

fn serve_request(request: Request, state: &SharedState) {
    if request.method() != &Method::Get {
        respond(
            request,
            Response::from_string("").with_status_code(StatusCode(405)),
        );
        return;
    }
    let request_url = request.url().to_string();
    let (path, query_string) = request_url
        .split_once('?')
        .map_or((request_url.as_str(), ""), |(path, query)| (path, query));
    let query = parse_query(query_string);

    match path {
        "/" | "/index.html" => respond(
            request,
            text_response(
                include_str!("../web/index.html"),
                "text/html; charset=utf-8",
            ),
        ),
        "/app.js" => respond(
            request,
            text_response(
                include_str!("../web/app.js"),
                "text/javascript; charset=utf-8",
            ),
        ),
        "/style.css" => respond(
            request,
            text_response(include_str!("../web/style.css"), "text/css; charset=utf-8"),
        ),
        "/api/meta" => {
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
        "/api/search" => {
            let state = state.read().unwrap();
            let filter = search_filter(&query);
            let ids = state.store.search(&filter);
            let total = ids.len();
            let offset = query
                .get("offset")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            let limit = query
                .get("limit")
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(100)
                .min(1000);
            let results = ids
                .iter()
                .skip(offset)
                .take(limit)
                .filter_map(|id| state.store.entries.get(*id))
                .collect::<Vec<_>>();
            respond(
                request,
                json_response(&json!({"total": total, "results": results})),
            );
        }
        "/api/context" => {
            let state = state.read().unwrap();
            let id = query
                .get("id")
                .and_then(|value| value.parse().ok())
                .unwrap_or(usize::MAX);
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
            let results = state.store.context(id, before, after);
            respond(request, json_response(&json!({"results": results})));
        }
        "/api/tail" => {
            let after = query
                .get("after")
                .and_then(|value| value.parse::<isize>().ok())
                .unwrap_or(-1);
            let state = state.read().unwrap();
            let results = state
                .store
                .entries
                .iter()
                .filter(|entry| entry.id as isize > after)
                .collect::<Vec<_>>();
            respond(request, json_response(&json!({"results": results})));
        }
        "/api/export" => {
            let state = state.read().unwrap();
            let ids = state.store.search(&search_filter(&query));
            let mut csv =
                String::from("id,source,line_number,timestamp,level,message,raw,fields\n");
            for id in ids {
                if let Some(entry) = state.store.entries.get(id) {
                    let fields = serde_json::to_string(&entry.fields).unwrap_or_default();
                    csv.push_str(
                        &[
                            entry.id.to_string(),
                            entry.source.clone(),
                            entry.line_number.to_string(),
                            entry.timestamp.clone().unwrap_or_default(),
                            entry.level.clone().unwrap_or_default(),
                            entry.message.clone(),
                            entry.raw.clone(),
                            fields,
                        ]
                        .iter()
                        .map(|field| csv_cell(field))
                        .collect::<Vec<_>>()
                        .join(","),
                    );
                    csv.push('\n');
                }
            }
            let response = text_response(csv, "text/csv; charset=utf-8").with_header(
                Header::from_bytes(
                    "Content-Disposition",
                    "attachment; filename=logloom-results.csv",
                )
                .unwrap(),
            );
            respond(request, response);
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

fn csv_cell(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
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
