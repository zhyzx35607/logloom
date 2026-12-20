use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempLogs {
    directory: PathBuf,
    early: PathBuf,
    late: PathBuf,
    undated: PathBuf,
    notes: PathBuf,
}

impl TempLogs {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("系统时间晚于 Unix 纪元")
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "logloom-request-trail-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&directory).expect("创建临时日志目录");
        Self {
            early: directory.join("early.log"),
            late: directory.join("late.jsonl"),
            undated: directory.join("undated.jsonl"),
            notes: directory.join("notes.jsonl"),
            directory,
        }
    }

    fn write(&self) {
        fs::write(
            &self.early,
            concat!(
                "2026-12-10T10:00:01Z INFO request_id=req-42 started\n",
                "2026-12-10T10:00:02Z INFO trace_id=req-42 forwarded\n",
                "2026-12-10T10:00:03Z INFO request_id=req-420 should-not-match\n",
            ),
        )
        .expect("写入早期日志");
        fs::write(
            &self.late,
            concat!(
                r#"{"timestamp":"2026-12-10T10:00:05Z","context":{"requestId":"req-42"},"message":"done"}"#,
                "\n",
                r#"{"timestamp":"2026-12-10T10:00:04Z","request_id":"other","message":"request_id=req-42 appears only in message"}"#,
                "\n",
            ),
        )
        .expect("写入晚期日志");
        fs::write(
            &self.undated,
            concat!(
                r#"{"context":{"requestId":"req-42"},"message":"timestamp unavailable"}"#,
                "\n",
            ),
        )
        .expect("写入无时间日志");
        fs::write(
            &self.notes,
            concat!(
                r#"{"message":"request_id=req-42 appears only in JSON message"}"#,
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

fn request_output(logs: &TempLogs, command_name: &str, options: &[&str]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_logloom"));
    command
        .arg(command_name)
        .arg("req-42")
        .arg(&logs.late)
        .arg(&logs.early)
        .arg(&logs.undated)
        .arg(&logs.notes)
        .arg("--json");
    command.args(options);
    command.output().expect("运行请求轨迹 CLI")
}

fn request_command(logs: &TempLogs, command_name: &str, kind: Option<&str>) -> Value {
    let options = kind.map(|kind| ["--kind", kind]);
    request_command_with_options(
        logs,
        command_name,
        options.as_ref().map_or(&[], |args| args),
    )
}

fn request_command_with_options(logs: &TempLogs, command_name: &str, options: &[&str]) -> Value {
    let output = request_output(logs, command_name, options);
    assert!(
        output.status.success(),
        "请求轨迹 CLI（{command_name}）失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("解析请求轨迹 JSON 输出")
}

fn request_trail(logs: &TempLogs, kind: Option<&str>) -> Value {
    request_command(logs, "request-trail", kind)
}

fn event_sources_and_lines(events: &[Value]) -> Vec<(&str, u64)> {
    events
        .iter()
        .map(|event| {
            (
                event["source"].as_str().expect("事件包含 source"),
                event["line_number"].as_u64().expect("事件包含行号"),
            )
        })
        .collect()
}

fn assert_path_line(event: &Value, path: &Path, line_number: u64) {
    assert_eq!(
        event["source"],
        path.to_string_lossy().as_ref(),
        "事件来源路径匹配"
    );
    assert_eq!(event["line_number"], line_number);
}

#[test]
fn cli_builds_exact_request_trail_across_files_and_identifier_kinds() {
    let logs = TempLogs::new();
    logs.write();

    let untyped = request_trail(&logs, None);
    for alias in ["request-timeline", "timeline", "请求时间线"] {
        assert_eq!(
            request_command(&logs, alias, None),
            untyped,
            "请求轨迹别名 {alias} 输出匹配"
        );
    }
    assert_eq!(untyped["request_id"], "req-42");
    let events = untyped["events"].as_array().expect("结果包含有时间事件");
    assert_eq!(events.len(), 3);
    assert_eq!(
        event_sources_and_lines(events),
        vec![
            (logs.early.to_string_lossy().as_ref(), 1),
            (logs.early.to_string_lossy().as_ref(), 2),
            (logs.late.to_string_lossy().as_ref(), 1),
        ]
    );
    assert_eq!(events[0]["timestamp"], "2026-12-10T10:00:01Z");
    assert!(events[0]["interval_seconds"].is_null());
    assert_eq!(events[1]["interval_seconds"].as_f64(), Some(1.0));
    assert_eq!(events[2]["interval_seconds"].as_f64(), Some(3.0));
    assert_eq!(
        events[0]["raw"],
        "2026-12-10T10:00:01Z INFO request_id=req-42 started"
    );
    assert_eq!(
        events[1]["raw"],
        "2026-12-10T10:00:02Z INFO trace_id=req-42 forwarded"
    );
    assert_path_line(&events[2], &logs.late, 1);

    let undated = untyped["undated_events"]
        .as_array()
        .expect("结果包含无时间事件");
    assert_eq!(undated.len(), 1);
    assert_path_line(&undated[0], &logs.undated, 1);
    assert_eq!(undated[0]["timestamp"], Value::Null);

    assert_eq!(
        untyped["observed_time_span"]["start"],
        "2026-12-10T10:00:01Z"
    );
    assert_eq!(untyped["observed_time_span"]["end"], "2026-12-10T10:00:05Z");
    assert_eq!(
        untyped["observed_time_span"]["duration_seconds"].as_f64(),
        Some(4.0)
    );

    let request_only = request_trail(&logs, Some("request_id"));
    let request_events = request_only["events"]
        .as_array()
        .expect("request_id 查询包含有时间事件");
    assert_eq!(request_events.len(), 2);
    assert_eq!(
        event_sources_and_lines(request_events),
        vec![
            (logs.early.to_string_lossy().as_ref(), 1),
            (logs.late.to_string_lossy().as_ref(), 1),
        ]
    );
    assert_eq!(
        request_only["undated_events"]
            .as_array()
            .expect("request_id 查询包含无时间事件")
            .len(),
        1
    );
    assert_eq!(
        request_only["observed_time_span"]["duration_seconds"].as_f64(),
        Some(4.0)
    );
}

#[test]
fn cli_matches_request_trail_by_field_and_rejects_conflicting_selectors() {
    let logs = TempLogs::new();
    logs.write();

    let field_match = request_command_with_options(
        &logs,
        "request-trail",
        &["--field", "context.requestId"],
    );
    assert_eq!(field_match["request_id"], "req-42");
    let events = field_match["events"]
        .as_array()
        .expect("字段查询结果包含有时间事件");
    assert_eq!(events.len(), 1);
    assert_path_line(&events[0], &logs.late, 1);
    let undated = field_match["undated_events"]
        .as_array()
        .expect("字段查询结果包含无时间事件");
    assert_eq!(undated.len(), 1);
    assert_path_line(&undated[0], &logs.undated, 1);

    for (options, expected_error) in [
        (
            &["--field", "context.requestId", "--kind", "request_id"][..],
            "--field 与 --kind 不能同时使用",
        ),
        (
            &["--field", "context.requestId", "--pattern", "req-42"][..],
            "--field 与 --pattern 不能同时使用",
        ),
    ] {
        let output = request_output(&logs, "request-trail", options);
        assert!(!output.status.success(), "冲突选项应返回错误");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected_error),
            "错误信息应包含 {expected_error}，实际为：{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
