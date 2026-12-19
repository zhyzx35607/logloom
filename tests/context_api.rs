use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct TempLogs {
    directory: PathBuf,
    api_path: PathBuf,
    worker_path: PathBuf,
}

impl TempLogs {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("系统时间晚于 Unix 纪元")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "logloom-context-api-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&directory).expect("创建临时日志目录");
        Self {
            api_path: directory.join("api.log"),
            worker_path: directory.join("worker.log"),
            directory,
        }
    }

    fn write(&self) {
        fs::write(&self.api_path, "api first\napi second\napi third\n").expect("写入 API 日志");
        fs::write(
            &self.worker_path,
            "worker first\nworker target\nworker third\n",
        )
        .expect("写入 worker 日志");
    }
}

impl Drop for TempLogs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

struct RunningServer {
    child: Child,
    address: String,
}

impl RunningServer {
    fn start(log_paths: &[&Path]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_logloom"));
        command
            .args(log_paths)
            .arg("--no-open")
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = command.spawn().expect("启动 logloom 服务");
        let stdout = child.stdout.take().expect("捕获服务标准输出");
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                match line {
                    Ok(line) => {
                        if sender.send(line).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut startup_output = Vec::new();
        while Instant::now() < deadline {
            match receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(line) => {
                    let address = line
                        .split_once("http://127.0.0.1:")
                        .and_then(|(_, suffix)| suffix.split_whitespace().next())
                        .map(|port| format!("http://127.0.0.1:{}", port.trim_end_matches('/')));
                    startup_output.push(line);
                    if let Some(address) = address {
                        return Self { child, address };
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(status) = child.try_wait().expect("检查服务进程") {
                        panic!(
                            "logloom 服务提前退出（{status}）：{}",
                            startup_output.join("\n")
                        );
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let _ = child.kill();
        let _ = child.wait();
        panic!("logloom 服务未在时限内启动：{}", startup_output.join("\n"));
    }

    fn get(&self, path: &str) -> (u16, String) {
        let address = self.address.strip_prefix("http://").expect("HTTP 地址");
        let mut stream = TcpStream::connect(address).expect("连接 logloom HTTP 服务");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("设置 HTTP 读取时限");
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
        )
        .expect("发送 HTTP 请求");
        let mut response = Vec::new();
        stream.read_to_end(&mut response).expect("读取 HTTP 响应");
        let response = String::from_utf8(response).expect("HTTP 响应为 UTF-8");
        let (headers, body) = response
            .split_once("\r\n\r\n")
            .expect("HTTP 响应包含头部和正文");
        let status = headers
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|status| status.parse().ok())
            .expect("HTTP 响应状态码");
        (status, body.to_string())
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn response_json(server: &RunningServer, path: &str) -> Value {
    let (status, body) = server.get(path);
    assert_eq!(status, 200, "上下文请求返回成功：{body}");
    serde_json::from_str(&body).expect("上下文请求返回 JSON")
}

fn assert_worker_context(context: &Value, worker_path: &Path) {
    let entries = context["results"].as_array().expect("上下文条目数组");
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry["id"].as_u64().expect("条目 ID"))
            .collect::<Vec<_>>(),
        vec![3, 4]
    );
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry["line_number"].as_u64().expect("行号"))
            .collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert!(entries
        .iter()
        .all(|entry| { entry["source"] == worker_path.to_string_lossy().as_ref() }));
    assert_eq!(entries[0]["raw"], "worker first");
    assert_eq!(entries[1]["raw"], "worker target");
}

#[test]
fn context_api_keeps_id_and_source_line_windows_with_their_source() {
    let logs = TempLogs::new();
    logs.write();
    let server = RunningServer::start(&[&logs.api_path, &logs.worker_path]);

    let id_context = response_json(&server, "/api/context?id=3&before=1&after=1");
    assert_worker_context(&id_context, &logs.worker_path);

    let line_context = response_json(
        &server,
        &format!(
            "/api/context?source={}&line_number=1&before=1&after=1",
            logs.worker_path.display()
        ),
    );
    assert_worker_context(&line_context, &logs.worker_path);
}

#[test]
fn diagnostic_export_intersects_selected_ids_with_query_and_source() {
    let logs = TempLogs::new();
    let api_lines = ["INFO API startup", "ERROR timeout at API boundary"];
    let worker_lines = [
        "ERROR timeout first selected worker line",
        "INFO first worker neighbor",
        "ERROR timeout unselected worker line",
        "ERROR unrelated selected worker line",
        "INFO final worker neighbor",
        "ERROR timeout final selected worker line",
    ];
    fs::write(&logs.api_path, api_lines.join("\n")).expect("写入 API 导出测试日志");
    fs::write(&logs.worker_path, worker_lines.join("\n")).expect("写入 worker 导出测试日志");
    let server = RunningServer::start(&[&logs.api_path, &logs.worker_path]);
    let encoded_source = logs
        .worker_path
        .to_string_lossy()
        .bytes()
        .map(|byte| format!("%{byte:02X}"))
        .collect::<String>();
    let path = format!("/api/diagnostic-export?q=timeout&source={encoded_source}&before=1&after=1");

    let (status, body) = server.get(&format!("{path}&ids=1,2,3,5,7"));
    assert_eq!(status, 200, "导出选中日志：{body}");
    assert!(body.contains("- 查询 `timeout`\n"), "{body}");
    assert!(body.contains("- 来源筛选 `worker.log`\n"), "{body}");
    assert!(body.contains("- 命中行数 2\n"), "{body}");
    assert!(body.contains("- 上下文窗口 前 1 行，后 1 行\n"), "{body}");
    assert!(
        !body.contains(logs.directory.to_string_lossy().as_ref()),
        "{body}"
    );
    let headings = body
        .lines()
        .filter(|line| line.starts_with("#### "))
        .collect::<Vec<_>>();
    assert_eq!(
        headings,
        [
            "#### 命中 — `worker.log`:1",
            "#### 上下文 — `worker.log`:2",
            "#### 上下文 — `worker.log`:5",
            "#### 命中 — `worker.log`:6",
        ],
        "{body}"
    );
    for line in [
        worker_lines[0],
        worker_lines[1],
        worker_lines[4],
        worker_lines[5],
    ] {
        assert!(
            body.lines().any(|row| row == line),
            "缺少原始日志 {line}：{body}"
        );
    }
    for line in api_lines.iter().chain(&worker_lines[2..4]) {
        assert!(!body.contains(line), "导出包含范围外日志 {line}：{body}");
    }

    let (status, body) = server.get(&format!("{path}&ids=1,5"));
    assert_eq!(status, 200, "导出空交集：{body}");
    assert!(body.contains("- 命中行数 0\n"), "{body}");
    assert!(body.contains("没有匹配的日志。"), "{body}");
    assert!(
        !body.lines().any(|line| line.starts_with("#### ")),
        "{body}"
    );

    for invalid_window in ["before=101", "after=invalid"] {
        let (status, body) = server.get(&format!("/api/diagnostic-export?{invalid_window}"));
        assert_eq!(status, 400, "无效前后文窗口 {invalid_window}：{body}");
    }
}

#[test]
fn error_group_query_filters_entries_before_aggregation_and_context_returns_original_lines() {
    let logs = TempLogs::new();
    fs::write(
        &logs.api_path,
        concat!(
            "{\"timestamp\":\"2026-12-14T10:00:00Z\",\"level\":\"INFO\",\"msg\":\"request started\",\"service\":\"api\"}\n",
            "{\"timestamp\":\"2026-12-14T10:00:01Z\",\"level\":\"ERROR\",\"msg\":\"ValueError: request_id=req-101 failed for item 41\",\"service\":\"api\"}\n",
            "{\"timestamp\":\"2026-12-14T10:00:02Z\",\"level\":\"INFO\",\"msg\":\"request_id=req-102 completed\",\"service\":\"api\"}\n",
            "{\"timestamp\":\"2026-12-14T10:00:03Z\",\"level\":\"ERROR\",\"msg\":\"ValueError: request_id=req-102 failed for item 41\",\"service\":\"api\"}\n",
            "{\"timestamp\":\"2026-12-14T10:00:04Z\",\"level\":\"ERROR\",\"msg\":\"ValueError: request_id=req-103 failed for item 42\",\"service\":\"api\"}\n",
        ),
    )
    .expect("写入 API 错误分组日志");
    fs::write(
        &logs.worker_path,
        "{\"timestamp\":\"2026-12-14T10:00:05Z\",\"level\":\"ERROR\",\"msg\":\"ValueError: request_id=req-201 failed for item 41\",\"service\":\"worker\"}\n",
    )
    .expect("写入 worker 错误分组日志");
    let server = RunningServer::start(&[&logs.api_path, &logs.worker_path]);

    let all_groups = response_json(&server, "/api/error-groups");
    assert_eq!(all_groups["total"], 2);
    let groups = all_groups["groups"].as_array().expect("错误分组数组");
    let repeated = groups
        .iter()
        .find(|group| {
            group["normalized_message"] == "valueerror: request_id=<request_id> failed for item 41"
        })
        .expect("item 41 错误组");
    assert_eq!(repeated["count"], 3);
    assert_eq!(repeated["first_id"], 1);
    assert_eq!(repeated["last_id"], 5);
    assert_eq!(
        repeated["first_source"],
        logs.api_path.to_string_lossy().as_ref()
    );
    assert_eq!(repeated["first_line_number"], 2);
    assert_eq!(
        repeated["last_source"],
        logs.worker_path.to_string_lossy().as_ref()
    );
    assert_eq!(repeated["last_line_number"], 1);
    assert_eq!(repeated["service"], Value::Null);
    assert_eq!(repeated["services"], serde_json::json!(["api", "worker"]));
    assert_eq!(
        repeated["entries"]
            .as_array()
            .expect("错误组日志条目")
            .iter()
            .map(|entry| entry["id"].as_u64().expect("日志条目 ID"))
            .collect::<Vec<_>>(),
        vec![1, 3, 5]
    );

    let filtered_groups = response_json(&server, "/api/error-groups?q=req-102");
    assert_eq!(filtered_groups["total"], 1);
    let filtered_group = &filtered_groups["groups"][0];
    assert_eq!(filtered_group["count"], 1);
    assert_eq!(filtered_group["first_id"], 3);
    assert_eq!(filtered_group["last_id"], 3);

    let context = response_json(&server, "/api/context?id=3&before=1&after=1");
    let entries = context["results"].as_array().expect("上下文条目数组");
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry["id"].as_u64().expect("上下文条目 ID"))
            .collect::<Vec<_>>(),
        vec![2, 3, 4]
    );
    assert!(entries
        .iter()
        .all(|entry| entry["source"] == logs.api_path.to_string_lossy().as_ref()));
    assert_eq!(entries[0]["raw"], "{\"timestamp\":\"2026-12-14T10:00:02Z\",\"level\":\"INFO\",\"msg\":\"request_id=req-102 completed\",\"service\":\"api\"}");
    assert_eq!(entries[1]["raw"], "{\"timestamp\":\"2026-12-14T10:00:03Z\",\"level\":\"ERROR\",\"msg\":\"ValueError: request_id=req-102 failed for item 41\",\"service\":\"api\"}");
    assert_eq!(entries[2]["raw"], "{\"timestamp\":\"2026-12-14T10:00:04Z\",\"level\":\"ERROR\",\"msg\":\"ValueError: request_id=req-103 failed for item 42\",\"service\":\"api\"}");

    let (status, markdown) = server.get(concat!(
        "/api/diagnostic-export?q=failed&error_level=ERROR",
        "&error_message=valueerror%3A+request_id%3D%3Crequest_id%3E+failed+for+item+41",
        "&ids=1,4,5&before=0&after=0",
    ));
    assert_eq!(status, 200, "导出错误分组查询：{markdown}");
    assert!(markdown.contains("- 错误分组级别 `ERROR`\n"), "{markdown}");
    assert!(
        markdown
            .contains("- 错误分组消息 `valueerror: request_id=<request_id> failed for item 41`\n"),
        "{markdown}"
    );
    assert!(markdown.contains("- 命中行数 2\n"), "{markdown}");
    let headings = markdown
        .lines()
        .filter(|line| line.starts_with("#### "))
        .collect::<Vec<_>>();
    assert_eq!(
        headings,
        ["#### 命中 — `api.log`:2", "#### 命中 — `worker.log`:1"],
        "{markdown}"
    );
    assert!(
        markdown.contains("request_id=req-101 failed for item 41"),
        "{markdown}"
    );
    assert!(
        markdown.contains("request_id=req-201 failed for item 41"),
        "{markdown}"
    );
    assert!(!markdown.contains("req-102"), "{markdown}");
    assert!(!markdown.contains("req-103"), "{markdown}");
}

#[test]
fn error_group_api_filters_and_exports_sanitized_json_and_html_reports() {
    let logs = TempLogs::new();
    fs::write(
        &logs.api_path,
        concat!(
            "{\"timestamp\":\"2026-12-14T10:00:00Z\",\"level\":\"ERROR\",\"message\":\"DatabaseError: connection pool exhausted request_id=api-1\",\"service\":\"api\",\"password\":\"api-password-secret\",\"api_key\":\"api-key-secret\"}\n",
            "{\"timestamp\":\"2026-12-14T10:00:01Z\",\"level\":\"ERROR\",\"message\":\"DatabaseError: connection pool exhausted request_id=api-2\",\"service\":\"api\",\"password\":\"api-password-secret\",\"api_key\":\"api-key-secret\"}\n",
            "{\"timestamp\":\"2026-12-14T10:00:02Z\",\"level\":\"ERROR\",\"message\":\"DatabaseError: connection pool exhausted request_id=api-3\",\"service\":\"api\",\"password\":\"api-password-secret\",\"api_key\":\"api-key-secret\"}\n",
            "{\"timestamp\":\"2026-12-14T10:00:03Z\",\"level\":\"ERROR\",\"message\":\"DatabaseError: connection pool exhausted request_id=api-4\",\"service\":\"api\",\"password\":\"api-password-secret\",\"api_key\":\"api-key-secret\"}\n",
        ),
    )
    .expect("写入 API 错误分组日志");
    fs::write(
        &logs.worker_path,
        "{\"timestamp\":\"2026-12-14T10:00:01Z\",\"level\":\"ERROR\",\"message\":\"DatabaseError: connection pool exhausted request_id=worker-1\",\"service\":\"worker\"}\n",
    )
    .expect("写入 worker 错误分组日志");
    let server = RunningServer::start(&[&logs.api_path, &logs.worker_path]);
    let filters = "group_service=api&group_level=ERROR&group_from=2026-12-14T10:00:00Z&group_to=2026-12-14T10:00:03Z";

    let groups = response_json(&server, &format!("/api/error-groups?{filters}"));
    assert_eq!(groups["total_groups"], 1);
    assert_eq!(groups["total_entries"], 4);
    assert_eq!(groups["filters"]["service"], "api");
    assert_eq!(groups["filters"]["level"], "ERROR");
    assert_eq!(groups["filters"]["from"], "2026-12-14T10:00:00Z");
    assert_eq!(groups["filters"]["to"], "2026-12-14T10:00:03Z");
    assert_eq!(groups["groups"][0]["count"], 4);

    let (status, json_body) =
        server.get(&format!("/api/error-groups/report?{filters}&format=json"));
    assert_eq!(status, 200, "JSON 错误分组报告返回成功：{json_body}");
    let report: Value = serde_json::from_str(&json_body).expect("错误分组报告返回 JSON");
    assert_eq!(report["total_entries"], 4);
    assert_eq!(report["filter"]["service"], "api");
    assert_eq!(report["groups"][0]["count"], 4);
    assert_eq!(report["groups"][0]["services"], serde_json::json!(["api"]));
    assert_eq!(report["groups"][0]["samples"].as_array().unwrap().len(), 3);
    assert_eq!(report["groups"][0]["samples"][0]["source"], "api.log");
    assert!(report["groups"][0].get("entries").is_none());
    for secret in ["api-password-secret", "api-key-secret"] {
        assert!(!json_body.contains(secret), "JSON 报告泄露敏感值 {secret}");
    }
    assert!(!json_body.contains(&logs.api_path.to_string_lossy().to_string()));

    let (status, html_body) =
        server.get(&format!("/api/error-groups/report?{filters}&format=html"));
    assert_eq!(status, 200, "HTML 错误分组报告返回成功：{html_body}");
    assert!(html_body.contains("<!doctype html>"));
    assert!(html_body.contains("DatabaseError: connection pool exhausted"));
    assert!(html_body.contains("api.log"));
    assert!(!html_body.contains("worker.log"));
    for secret in ["api-password-secret", "api-key-secret"] {
        assert!(!html_body.contains(secret), "HTML 报告泄露敏感值 {secret}");
    }

    let (status, body) = server.get("/api/error-groups/report?format=markdown");
    assert_eq!(status, 400, "不支持的报告格式返回错误：{body}");
}
