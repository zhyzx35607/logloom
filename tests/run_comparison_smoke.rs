use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

struct TempLogs {
    directory: PathBuf,
    left: PathBuf,
    right: PathBuf,
}

impl TempLogs {
    fn new() -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("系统时间晚于 Unix 纪元")
            .as_nanos();
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            ".logloom-run-comparison-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir(&directory).expect("创建临时日志目录");
        Self {
            left: directory.join("before.log"),
            right: directory.join("after.log"),
            directory,
        }
    }

    fn write(&self, left: &[&str], right: &[&str]) {
        fs::write(&self.left, format!("{}\n", left.join("\n"))).expect("写入左侧日志");
        fs::write(&self.right, format!("{}\n", right.join("\n"))).expect("写入右侧日志");
    }
}

impl Drop for TempLogs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn compare(left: &Path, right: &Path, normalize: bool) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_logloom"));
    command.arg("compare").arg(left).arg(right).arg("--json");
    if !normalize {
        command.arg("--no-normalize");
    }
    let output = command.output().expect("运行 logloom compare");
    assert!(
        output.status.success(),
        "CLI 比较失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("解析 CLI JSON 输出")
}

fn group<'a>(result: &'a Value, kind: &str) -> &'a Value {
    result["groups"]
        .as_array()
        .expect("结果包含 groups")
        .iter()
        .find(|group| group["kind"] == kind)
        .unwrap_or_else(|| panic!("缺少 {kind} 消息组：{result}"))
}

#[test]
fn cli_compares_real_logs_and_can_disable_dynamic_field_normalization() {
    let logs = TempLogs::new();
    let left = [
        "2026-12-10T10:00:00Z ERROR 请求失败 request_id=req-101",
        "2026-12-10T10:00:01Z ERROR 请求失败 request_id=req-102",
        "2026-12-10T10:00:02Z ERROR 已消失的错误",
        "2026-12-10T10:00:03Z WARN 缓存降级 request_id=req-301",
        "2026-12-10T10:00:04Z WARN 缓存降级 request_id=req-302",
        "2026-12-10T10:00:05Z INFO 稳定的成功记录",
    ];
    let right = [
        "2026-12-11T11:00:00Z ERROR 请求失败 request_id=req-201",
        "2026-12-11T11:00:01Z ERROR 请求失败 request_id=req-202",
        "2026-12-11T11:00:02Z ERROR 请求失败 request_id=req-203",
        "2026-12-11T11:00:03Z ERROR 新出现的错误",
        "2026-12-11T11:00:04Z WARN 缓存降级 request_id=req-399",
        "2026-12-11T11:00:05Z INFO 稳定的成功记录",
    ];
    logs.write(&left, &right);

    let normalized = compare(&logs.left, &logs.right, true);
    assert_eq!(normalized["counts"]["added"], 1);
    assert_eq!(normalized["counts"]["removed"], 1);
    assert_eq!(normalized["counts"]["increased"], 1);
    assert_eq!(normalized["counts"]["unchanged"], 1);
    assert_eq!(normalized["counts"]["decreased"], 1);

    let increased = normalized["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| {
            group["kind"] == "increased" && group["message"].as_str().unwrap().contains("请求失败")
        })
        .expect("请求失败消息组次数增多");
    assert_eq!(increased["level"], "error");
    assert_eq!(increased["left_count"], 2);
    assert_eq!(increased["right_count"], 3);
    assert_eq!(
        increased["left_entries"][0]["source"],
        logs.left.to_string_lossy().as_ref()
    );
    assert_eq!(increased["left_entries"][0]["line_number"], 1);
    assert_eq!(increased["right_entries"][2]["line_number"], 3);
    assert_eq!(increased["right_entries"][2]["raw"], right[2]);

    let added = group(&normalized, "added");
    assert_eq!(added["right_count"], 1);
    assert_eq!(added["right_entries"][0]["line_number"], 4);
    assert_eq!(added["right_entries"][0]["raw"], right[3]);
    let removed = group(&normalized, "removed");
    assert_eq!(removed["left_count"], 1);
    assert_eq!(removed["left_entries"][0]["line_number"], 3);
    assert_eq!(removed["left_entries"][0]["raw"], left[2]);
    let decreased = group(&normalized, "decreased");
    assert_eq!(decreased["left_count"], 2);
    assert_eq!(decreased["right_count"], 1);
    assert_eq!(decreased["left_entries"][1]["line_number"], 5);
    assert_eq!(decreased["right_entries"][0]["raw"], right[4]);
    let unchanged = group(&normalized, "unchanged");
    assert_eq!(unchanged["left_count"], 1);
    assert_eq!(unchanged["right_count"], 1);
    assert_eq!(unchanged["left_entries"][0]["raw"], left[5]);
    assert_eq!(unchanged["right_entries"][0]["line_number"], 6);

    let exact = compare(&logs.left, &logs.right, false);
    assert_eq!(exact["counts"]["increased"], 0);
    assert_eq!(exact["counts"]["unchanged"], 0);
    assert!(exact["groups"].as_array().unwrap().iter().any(|group| {
        group["kind"] == "removed"
            && group["left_entries"][0]["raw"] == left[0]
            && group["left_entries"][0]["line_number"] == 1
    }));
    assert!(exact["groups"].as_array().unwrap().iter().any(|group| {
        group["kind"] == "added"
            && group["right_entries"][0]["raw"] == right[0]
            && group["right_entries"][0]["line_number"] == 1
    }));
    assert!(exact["groups"].as_array().unwrap().iter().any(|group| {
        group["kind"] == "removed"
            && group["left_entries"][0]["raw"] == left[5]
            && group["left_entries"][0]["line_number"] == 6
    }));
    assert!(exact["groups"].as_array().unwrap().iter().any(|group| {
        group["kind"] == "added"
            && group["right_entries"][0]["raw"] == right[5]
            && group["right_entries"][0]["line_number"] == 6
    }));
}
