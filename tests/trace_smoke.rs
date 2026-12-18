use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempLogs {
    directory: PathBuf,
    api: PathBuf,
    worker: PathBuf,
    nested: PathBuf,
}

impl TempLogs {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("系统时间晚于 Unix 纪元")
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("logloom-trace-{}-{nonce}", std::process::id()));
        fs::create_dir_all(directory.join("nested")).expect("创建临时日志目录");
        Self {
            api: directory.join("api.jsonl"),
            worker: directory.join("worker.log"),
            nested: directory.join("nested"),
            directory,
        }
    }

    fn write(&self) {
        fs::write(
            &self.api,
            concat!(
                r#"{"timestamp":"2026-12-10T10:00:03Z","request_id":"req-42","context":{"tenant":"acme"},"message":"api done"}"#,
                "\n",
                r#"{"timestamp":"2026-12-10T10:00:04Z","request_id":"req-420","context":{"tenant":"acme-prod"},"message":"near request"}"#,
                "\n",
                r#"{"timestamp":"2026-12-10T10:00:05Z","trace_id":"req-42","context":{"tenant":"trace-only"},"message":"trace identifier only"}"#,
                "\n",
                r#"{"timestamp":"2026-12-10T10:00:06Z","request_id":"other","context":{"tenant":"other"},"message":"request_id=req-42 appears only in message"}"#,
                "\n",
                r#"{"context":{"request_id":"req-42","tenant":"acme"},"message":"undated api event"}"#,
                "\n",
            ),
        )
        .expect("写入 API 日志");
        fs::write(
            &self.worker,
            concat!(
                "2026-12-10T10:00:01Z INFO request_id=req-42 context.tenant=acme worker started\n",
                "2026-12-10T10:00:02Z INFO request_id=req-420 context.tenant=acme-prod near request\n",
                "request_id=req-42 context.tenant=acme undated worker event\n",
            ),
        )
        .expect("写入 worker 日志");
        fs::write(
            self.nested.join("notes.jsonl"),
            concat!(
                r#"{"timestamp":"2026-12-10T10:00:07Z","request_id":"other","message":"request_id=req-42 appears only in JSON message"}"#,
                "\n",
            ),
        )
        .expect("写入干扰日志");
    }
}

impl Drop for TempLogs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn run_trace(args: &[String]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_logloom"))
        .args(args)
        .output()
        .expect("运行 trace CLI")
}

fn run_trace_json(args: &[String]) -> Value {
    let output = run_trace(args);
    assert!(
        output.status.success(),
        "trace CLI 失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("解析 trace JSON 输出")
}

fn path_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn trace_defaults_to_request_id_and_preserves_exact_matches() {
    let logs = TempLogs::new();
    logs.write();
    let args = vec![
        "trace".to_string(),
        "--request-id".to_string(),
        "req-42".to_string(),
        "--json".to_string(),
        path_arg(&logs.directory),
    ];

    let trail = run_trace_json(&args);
    assert_eq!(trail["request_id"], "req-42");
    let events = trail["events"].as_array().expect("结果包含有时间事件");
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[0]["raw"],
        "2026-12-10T10:00:01Z INFO request_id=req-42 context.tenant=acme worker started"
    );
    assert_eq!(
        events[1]["raw"],
        r#"{"timestamp":"2026-12-10T10:00:03Z","request_id":"req-42","context":{"tenant":"acme"},"message":"api done"}"#
    );
    let undated = trail["undated_events"]
        .as_array()
        .expect("结果包含无时间事件");
    assert_eq!(undated.len(), 2);
    assert_eq!(
        undated[0]["raw"],
        r#"{"context":{"request_id":"req-42","tenant":"acme"},"message":"undated api event"}"#
    );
    assert_eq!(
        undated[1]["raw"],
        "request_id=req-42 context.tenant=acme undated worker event"
    );
    assert_eq!(trail["observed_time_span"]["duration_seconds"], 2.0);
    assert!(events.iter().all(|event| !event["raw"]
        .as_str()
        .unwrap_or_default()
        .contains("req-420")));
    assert!(undated.iter().all(|event| !event["raw"]
        .as_str()
        .unwrap_or_default()
        .contains("JSON message")));
}

#[test]
fn trace_field_matches_nested_json_and_text_fields() {
    let logs = TempLogs::new();
    logs.write();
    let args = vec![
        "trace".to_string(),
        "--request-id".to_string(),
        "acme".to_string(),
        "--field".to_string(),
        "context.tenant".to_string(),
        "--json".to_string(),
        path_arg(&logs.directory),
    ];

    let trail = run_trace_json(&args);
    assert_eq!(trail["request_id"], "acme");
    let events = trail["events"].as_array().expect("结果包含有时间事件");
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[0]["raw"],
        "2026-12-10T10:00:01Z INFO request_id=req-42 context.tenant=acme worker started"
    );
    assert_eq!(
        events[1]["raw"],
        r#"{"timestamp":"2026-12-10T10:00:03Z","request_id":"req-42","context":{"tenant":"acme"},"message":"api done"}"#
    );
    let undated = trail["undated_events"].as_array().unwrap();
    assert_eq!(undated.len(), 2);
    assert_eq!(
        undated[0]["raw"],
        r#"{"context":{"request_id":"req-42","tenant":"acme"},"message":"undated api event"}"#
    );
    assert_eq!(
        undated[1]["raw"],
        "request_id=req-42 context.tenant=acme undated worker event"
    );
}

#[test]
fn trace_supports_aliases_and_text_output() {
    let logs = TempLogs::new();
    logs.write();
    let args = vec![
        "请求追踪".to_string(),
        "--请求编号".to_string(),
        "req-42".to_string(),
        "--请求字段".to_string(),
        "request_id".to_string(),
        path_arg(&logs.api),
        path_arg(&logs.worker),
    ];
    let output = run_trace(&args);
    assert!(
        output.status.success(),
        "trace 中文别名失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).expect("读取 trace 文本输出");
    assert!(text.contains("请求字段：request_id = req-42"));
    assert!(text.contains("匹配记录：4 条"));
    assert!(text.contains("undated api event"));
    assert!(text.contains("request_id=req-42 context.tenant=acme undated worker event"));
}

#[test]
fn trace_requires_request_id() {
    let logs = TempLogs::new();
    logs.write();
    let args = vec!["trace".to_string(), path_arg(&logs.api)];
    let output = run_trace(&args);
    assert!(!output.status.success());
}
