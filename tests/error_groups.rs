use logloom::error_groups::{error_group_report, ErrorGroupFilter};
use logloom::LogStore;

#[test]
fn groups_repeated_errors_with_counts_locations_and_original_entries() {
    let mut store = LogStore::new();
    store.append_line(
        "api.log",
        12,
        r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","message":"ValueError: request_id=req-123 failed"}"#,
    );
    store.append_line(
        "worker.log",
        7,
        r#"{"timestamp":"2026-12-14T10:01:00Z","level":"error","message":"valueerror: request_id=req-456 failed"}"#,
    );
    store.append_line(
        "api.log",
        13,
        r#"{"level":"WARN","message":"request_id=req-789 failed"}"#,
    );

    let report = error_group_report(&store.entries, &ErrorGroupFilter::default());

    assert_eq!(report.total, 1);
    assert_eq!(report.total_groups, 1);
    assert_eq!(report.total_entries, 2);

    let group = &report.groups[0];
    assert_eq!(group.level, "ERROR");
    assert_eq!(group.error_type, "ValueError");
    assert_eq!(group.count, 2);
    assert_eq!(group.message, "ValueError: request_id=req-123 failed");
    assert_eq!(
        group.normalized_message,
        "valueerror: request_id=<request_id> failed"
    );
    assert_eq!(group.first_id, 0);
    assert_eq!(group.first_source, "api.log");
    assert_eq!(group.first_line_number, 12);
    assert_eq!(group.last_id, 1);
    assert_eq!(group.last_source, "worker.log");
    assert_eq!(group.last_line_number, 7);
    assert_eq!(group.entries.len(), 2);
    assert_eq!(
        group.entries[0].raw,
        r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","message":"ValueError: request_id=req-123 failed"}"#
    );
    assert_eq!(
        group.entries[1].raw,
        r#"{"timestamp":"2026-12-14T10:01:00Z","level":"error","message":"valueerror: request_id=req-456 failed"}"#
    );

    let serialized = serde_json::to_value(&report).expect("report serializes");
    assert_eq!(
        serialized["groups"][0]["entries"][0]["raw"],
        group.entries[0].raw
    );
}

#[test]
fn report_has_no_groups_when_there_are_no_error_level_entries() {
    let mut store = LogStore::new();
    store.append_line("api.log", 1, r#"{"level":"INFO","message":"started"}"#);
    store.append_line("api.log", 2, r#"{"level":"WARN","message":"slow request"}"#);

    let report = error_group_report(&store.entries, &ErrorGroupFilter::default());

    assert_eq!(report.total, 0);
    assert_eq!(report.total_groups, 0);
    assert_eq!(report.total_entries, 0);
    assert!(report.groups.is_empty());
}
