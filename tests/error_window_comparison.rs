use logloom::run_comparison::{compare_error_windows, ChangeKind};
use logloom::{time_navigation::parse_timestamp, LogEntry};
use std::collections::BTreeMap;

fn entry(id: usize, timestamp: Option<&str>, level: Option<&str>, message: &str) -> LogEntry {
    LogEntry {
        id,
        source: "app.log".to_string(),
        line_number: id + 1,
        timestamp: timestamp.map(str::to_string),
        level: level.map(str::to_string),
        message: message.to_string(),
        raw: message.to_string(),
        fields: BTreeMap::new(),
    }
}

fn push_entry(
    entries: &mut Vec<LogEntry>,
    timestamp: Option<&str>,
    level: Option<&str>,
    message: &str,
) {
    let id = entries.len();
    entries.push(entry(id, timestamp, level, message));
}

fn group<'a>(
    groups: &'a [logloom::run_comparison::ErrorWindowComparisonGroup],
    normalized_message: &str,
) -> &'a logloom::run_comparison::ErrorWindowComparisonGroup {
    groups
        .iter()
        .find(|group| group.normalized_message == normalized_message)
        .unwrap_or_else(|| panic!("missing group {normalized_message:?}"))
}

#[test]
fn compares_error_levels_and_normalized_per_minute_rates() {
    let mut entries = Vec::new();
    for request_id in ["base-1", "base-2"] {
        push_entry(
            &mut entries,
            Some("2025-04-05T10:00:00Z"),
            Some("ERROR"),
            &format!("request failed request_id={request_id}"),
        );
    }
    for _ in 0..4 {
        push_entry(
            &mut entries,
            Some("2025-04-05T10:01:00Z"),
            Some("FATAL"),
            "cpu pressure",
        );
    }
    for _ in 0..2 {
        push_entry(
            &mut entries,
            Some("2025-04-05T10:02:00Z"),
            Some("CRITICAL"),
            "stable pattern",
        );
    }
    push_entry(
        &mut entries,
        Some("2025-04-05T10:02:00Z"),
        Some("ERROR"),
        "resolved pattern",
    );

    for request_id in [
        "incident-1",
        "incident-2",
        "incident-3",
        "incident-4",
        "incident-5",
        "incident-6",
    ] {
        push_entry(
            &mut entries,
            Some("2025-04-05T11:00:00Z"),
            Some("ERROR"),
            &format!("request failed request_id={request_id}"),
        );
    }
    for _ in 0..2 {
        push_entry(
            &mut entries,
            Some("2025-04-05T11:02:00Z"),
            Some("FATAL"),
            "cpu pressure",
        );
    }
    for _ in 0..4 {
        push_entry(
            &mut entries,
            Some("2025-04-05T11:04:00Z"),
            Some("CRITICAL"),
            "stable pattern",
        );
    }
    push_entry(
        &mut entries,
        Some("2025-04-05T11:04:00Z"),
        Some("CRITICAL"),
        "new pattern",
    );
    push_entry(
        &mut entries,
        Some("2025-04-05T10:01:00Z"),
        Some("WARN"),
        "warning pattern",
    );
    push_entry(
        &mut entries,
        Some("2025-04-05T11:01:00Z"),
        Some("INFO"),
        "informational pattern",
    );
    push_entry(
        &mut entries,
        None,
        Some("CRITICAL"),
        "untimestamped pattern",
    );

    let comparison = compare_error_windows(
        &entries,
        "2025-04-05T10:00:00Z",
        "2025-04-05T10:02:00Z",
        "2025-04-05T11:00:00Z",
        "2025-04-05T11:04:00Z",
    )
    .unwrap();

    assert_eq!(comparison.baseline.count, 9);
    assert_eq!(comparison.incident.count, 13);
    assert_eq!(comparison.baseline.duration_seconds, 120.0);
    assert_eq!(comparison.incident.duration_seconds, 240.0);

    let request_group = group(&comparison.groups, "request failed request_id=<请求编号>");
    assert_eq!(request_group.kind, ChangeKind::Increased);
    assert_eq!(request_group.baseline_count, 2);
    assert_eq!(request_group.incident_count, 6);
    assert_eq!(request_group.baseline_per_minute, 1.0);
    assert_eq!(request_group.incident_per_minute, 1.5);
    assert_eq!(request_group.delta_per_minute, 0.5);
    assert_eq!(request_group.baseline_entries[0].line_number, 1);
    assert_eq!(
        request_group.incident_entries[0].raw,
        "request failed request_id=incident-1"
    );

    let cpu_group = group(&comparison.groups, "cpu pressure");
    assert_eq!(cpu_group.kind, ChangeKind::Decreased);
    assert_eq!(cpu_group.baseline_per_minute, 2.0);
    assert_eq!(cpu_group.incident_per_minute, 0.5);

    let stable_group = group(&comparison.groups, "stable pattern");
    assert_eq!(stable_group.kind, ChangeKind::Unchanged);
    assert_eq!(stable_group.baseline_per_minute, 1.0);
    assert_eq!(stable_group.incident_per_minute, 1.0);

    assert_eq!(
        group(&comparison.groups, "resolved pattern").kind,
        ChangeKind::Removed
    );
    assert_eq!(
        group(&comparison.groups, "new pattern").kind,
        ChangeKind::Added
    );
    assert_eq!(comparison.groups.len(), 5);
}

#[test]
fn includes_date_and_minute_precision_upper_boundaries() {
    let entries = vec![
        entry(
            0,
            Some("2025-04-05T23:59:59Z"),
            Some("FATAL"),
            "last second of date",
        ),
        entry(
            1,
            Some("2025-04-06T00:00:00Z"),
            Some("ERROR"),
            "first second after date",
        ),
        entry(
            2,
            Some("2025-04-06T11:00:59.999Z"),
            Some("CRITICAL"),
            "last fraction of minute",
        ),
        entry(
            3,
            Some("2025-04-06T11:01:00Z"),
            Some("ERROR"),
            "first second after minute",
        ),
    ];

    let comparison = compare_error_windows(
        &entries,
        "2025-04-05",
        "2025-04-05",
        "2025-04-06T11:00:00Z",
        "2025-04-06T11:00",
    )
    .unwrap();

    assert_eq!(comparison.baseline.count, 1);
    assert_eq!(comparison.incident.count, 1);
    assert_eq!(comparison.baseline.duration_seconds, 86_400.0);
    assert_eq!(comparison.incident.duration_seconds, 60.0);
    assert_eq!(
        comparison.baseline.start,
        parse_timestamp("2025-04-05").unwrap()
    );
    assert_eq!(
        comparison.baseline.end,
        parse_timestamp("2025-04-05").unwrap()
    );
}

#[test]
fn rejects_invalid_and_reversed_window_bounds() {
    let entries = Vec::new();

    let invalid = compare_error_windows(
        &entries,
        "invalid",
        "2025-04-05",
        "2025-04-06",
        "2025-04-06",
    )
    .unwrap_err();
    assert!(invalid.contains("baseline_from"));

    let reversed = compare_error_windows(
        &entries,
        "2025-04-06",
        "2025-04-05",
        "2025-04-06",
        "2025-04-06",
    )
    .unwrap_err();
    assert!(reversed.contains("baseline_from"));
}
