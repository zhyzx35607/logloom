use logloom::error_groups::{
    error_group_export, error_group_report, render_error_group_export_html, ErrorGroupFilter,
};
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

#[test]
fn export_keeps_aggregates_and_filters_but_redacts_secrets_and_raw_paths() {
    let mut store = LogStore::new();
    for line in 1..=4 {
        store.append_line(
            "/private/logs/api<&.log",
            line,
            r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","service":"payments","message":"ValueError: password=pass-123 token=tok-456 api_key=key-789 Bearer bearer-abc alice@example.com 192.0.2.15 <script>alert(1)</script> & done"}"#,
        );
    }
    let filter = ErrorGroupFilter {
        source: Some("/private/logs/api<&.log".to_string()),
        service: Some("payments".to_string()),
        level: Some("ERROR".to_string()),
        from: Some("2026-12-14T00:00:00Z".to_string()),
        to: Some("2026-12-14T23:59:59Z".to_string()),
    };

    let export = error_group_export(&store.entries, &filter);

    assert_eq!(export.filter.source.as_deref(), Some("api<&.log"));
    assert_eq!(export.filter.service.as_deref(), Some("payments"));
    assert_eq!(export.filter.level.as_deref(), Some("ERROR"));
    assert_eq!(export.filter.from.as_deref(), Some("2026-12-14T00:00:00Z"));
    assert_eq!(export.filter.to.as_deref(), Some("2026-12-14T23:59:59Z"));
    assert_eq!(export.total, 1);
    assert_eq!(export.total_groups, 1);
    assert_eq!(export.total_entries, 4);
    assert_eq!(export.groups[0].count, 4);
    assert_eq!(export.groups[0].samples.len(), 3);

    let serialized = serde_json::to_string(&export).expect("export serializes");
    for sensitive_value in [
        "pass-123",
        "tok-456",
        "key-789",
        "bearer-abc",
        "alice@example.com",
        "192.0.2.15",
        "/private/logs/",
        "\"raw\"",
    ] {
        assert!(
            !serialized.contains(sensitive_value),
            "leaked {sensitive_value}"
        );
    }
    assert!(serialized.contains("[REDACTED]"));
    assert!(serialized.contains("[REDACTED_EMAIL]"));
    assert!(serialized.contains("[REDACTED_IP]"));
    assert!(serialized.contains("\"samples\""));
}

#[test]
fn export_html_escapes_untrusted_text_and_is_a_static_chinese_report() {
    let mut store = LogStore::new();
    store.append_line(
        "/private/logs/api<&.log",
        1,
        r#"{"level":"ERROR","message":"ValueError: <script>alert(1)</script> & unsafe"}"#,
    );
    let export = error_group_export(&store.entries, &ErrorGroupFilter::default());

    let html = render_error_group_export_html(&export);

    assert!(html.contains("lang=\"zh-CN\""));
    assert!(html.contains("错误分组报告"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; unsafe"));
    assert!(html.contains("api&lt;&amp;.log"));
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(!html.contains("/private/logs/"));
}

#[test]
fn export_html_explains_when_no_entries_match_filters() {
    let mut store = LogStore::new();
    store.append_line(
        "api.log",
        1,
        r#"{"level":"ERROR","service":"api","message":"request failed"}"#,
    );
    let filter = ErrorGroupFilter {
        service: Some("worker".to_string()),
        ..ErrorGroupFilter::default()
    };
    let export = error_group_export(&store.entries, &filter);

    let html = render_error_group_export_html(&export);

    assert!(html.contains("当前筛选条件下没有匹配的错误记录。"));
    assert!(html.contains("<strong>0</strong><span>个错误分组</span>"));
    assert!(html.contains("<strong>0</strong><span>条错误记录</span>"));
    assert!(html.contains("worker"));
    assert!(!html.contains("分组总数"));
    assert!(!html.contains("<article class=\"group\">"));
}
