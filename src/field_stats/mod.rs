//! Group log entries by a structured field and retain their source locations.

use crate::time_navigation::{at_or_after, at_or_before, parse_timestamp};
use crate::LogEntry;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldStatsFilter {
    pub field: String,
    pub value: Option<String>,
    pub source: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FieldStatsReport {
    pub field: String,
    pub recognized: bool,
    pub total: usize,
    pub total_groups: usize,
    pub total_entries: usize,
    pub groups: Vec<FieldValueGroup>,
}

#[derive(Clone, Debug, Serialize)]
pub struct FieldValueGroup {
    pub value: String,
    pub count: usize,
    pub percentage: f64,
    pub first_id: usize,
    pub last_id: usize,
    pub first_timestamp: Option<String>,
    pub last_timestamp: Option<String>,
    pub first_source: String,
    pub first_line_number: usize,
    pub last_source: String,
    pub last_line_number: usize,
    pub entries: Vec<LogEntry>,
}

/// List the distinct parsed field names in stable alphabetical order.
pub fn available_fields(entries: &[LogEntry]) -> Vec<String> {
    entries
        .iter()
        .flat_map(|entry| entry.fields.keys().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Group entries by a field after applying value, source, and inclusive time filters.
pub fn field_stats_report(entries: &[LogEntry], filter: &FieldStatsFilter) -> FieldStatsReport {
    let mut grouped = BTreeMap::<String, Vec<LogEntry>>::new();
    let matched_field = (!filter.field.trim().is_empty())
        .then(|| {
            entries
                .iter()
                .find_map(|entry| find_field(entry, &filter.field))
        })
        .flatten();
    let recognized = matched_field.is_some();
    let resolved_field = matched_field
        .map(|(name, _)| name.to_string())
        .unwrap_or_else(|| filter.field.clone());

    if !filter.field.trim().is_empty() {
        for entry in entries.iter().filter(|entry| matches_filter(entry, filter)) {
            let Some((_, value)) = find_field(entry, &filter.field) else {
                continue;
            };
            grouped
                .entry(value.to_string())
                .or_default()
                .push(entry.clone());
        }
    }

    let total_entries = grouped.values().map(Vec::len).sum();
    let mut groups = grouped
        .into_iter()
        .map(|(value, entries)| build_value_group(value, entries, total_entries))
        .collect::<Vec<_>>();
    groups.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.value.cmp(&right.value))
    });

    let total_groups = groups.len();
    FieldStatsReport {
        field: resolved_field,
        recognized,
        total: total_groups,
        total_groups,
        total_entries,
        groups,
    }
}

fn matches_filter(entry: &LogEntry, filter: &FieldStatsFilter) -> bool {
    if filter
        .source
        .as_deref()
        .filter(|source| !source.trim().is_empty())
        .is_some_and(|source| entry.source != source)
    {
        return false;
    }
    if filter.from.as_deref().is_some_and(|from| {
        !from.trim().is_empty()
            && entry
                .timestamp
                .as_deref()
                .is_none_or(|timestamp| !at_or_after(timestamp, from))
    }) {
        return false;
    }
    if filter.to.as_deref().is_some_and(|to| {
        !to.trim().is_empty()
            && entry
                .timestamp
                .as_deref()
                .is_none_or(|timestamp| !at_or_before(timestamp, to))
    }) {
        return false;
    }
    if let Some(value) = filter.value.as_deref().filter(|value| !value.is_empty()) {
        let value = value.to_lowercase();
        if find_field(entry, &filter.field)
            .is_none_or(|(_, field_value)| !field_value.to_lowercase().contains(&value))
        {
            return false;
        }
    }
    true
}

fn find_field<'a>(entry: &'a LogEntry, requested: &str) -> Option<(&'a str, &'a str)> {
    entry
        .fields
        .get_key_value(requested)
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .or_else(|| {
            entry
                .fields
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(requested))
                .map(|(name, value)| (name.as_str(), value.as_str()))
        })
}

fn build_value_group(
    value: String,
    entries: Vec<LogEntry>,
    total_entries: usize,
) -> FieldValueGroup {
    let first = entries
        .first()
        .expect("a value group contains at least one entry");
    let last = entries
        .last()
        .expect("a value group contains at least one entry");
    FieldValueGroup {
        value,
        count: entries.len(),
        percentage: entries.len() as f64 * 100.0 / total_entries as f64,
        first_id: first.id,
        last_id: last.id,
        first_timestamp: timestamp_extreme(&entries, true),
        last_timestamp: timestamp_extreme(&entries, false),
        first_source: first.source.clone(),
        first_line_number: first.line_number,
        last_source: last.source.clone(),
        last_line_number: last.line_number,
        entries,
    }
}

fn timestamp_extreme(entries: &[LogEntry], earliest: bool) -> Option<String> {
    let timestamps = entries.iter().filter_map(|entry| {
        entry
            .timestamp
            .as_deref()
            .and_then(parse_timestamp)
            .map(|instant| (instant, entry.timestamp.as_deref().unwrap_or_default()))
    });
    let selected = if earliest {
        timestamps.min_by(|(left, _), (right, _)| left.total_cmp(right))
    } else {
        timestamps.max_by(|(left, _), (right, _)| left.total_cmp(right))
    };
    selected.map(|(_, timestamp)| timestamp.to_string())
}

#[cfg(test)]
mod tests {
    use super::{available_fields, field_stats_report, FieldStatsFilter};
    use crate::LogStore;

    #[test]
    fn field_values_are_grouped_with_counts_and_source_locations() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            8,
            r#"{"timestamp":"2026-12-16T10:00:00Z","service":"api","level":"INFO"}"#,
        );
        store.append_line("worker.log", 31, "2026-12-16T10:01:00Z INFO service=worker");
        store.append_line(
            "api.log",
            9,
            r#"{"timestamp":"2026-12-16T10:02:00Z","service":"api"}"#,
        );

        let report = field_stats_report(
            &store.entries,
            &FieldStatsFilter {
                field: "service".to_string(),
                ..FieldStatsFilter::default()
            },
        );

        assert_eq!(report.field, "service");
        assert_eq!(report.total, 2);
        assert_eq!(report.total_entries, 3);
        let api = &report.groups[0];
        assert_eq!(api.value, "api");
        assert_eq!(api.count, 2);
        assert_eq!(api.first_id, 0);
        assert_eq!(api.last_id, 2);
        assert_eq!(api.first_timestamp.as_deref(), Some("2026-12-16T10:00:00Z"));
        assert_eq!(api.last_timestamp.as_deref(), Some("2026-12-16T10:02:00Z"));
        assert_eq!(api.first_source, "api.log");
        assert_eq!(api.first_line_number, 8);
        assert_eq!(api.last_line_number, 9);
        assert_eq!(api.entries[0].raw, store.entries[0].raw);
    }

    #[test]
    fn field_stats_apply_source_and_inclusive_time_filters_before_grouping() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-16T10:00:00Z","status":200}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"timestamp":"2026-12-16T10:01:00Z","status":500}"#,
        );
        store.append_line(
            "worker.log",
            6,
            r#"{"timestamp":"2026-12-16T10:01:00Z","status":200}"#,
        );
        store.append_line("api.log", 8, r#"{"status":200}"#);

        let unfiltered = field_stats_report(
            &store.entries,
            &FieldStatsFilter {
                field: "status".to_string(),
                ..FieldStatsFilter::default()
            },
        );
        assert_eq!(unfiltered.total_entries, 4);
        let unfiltered_200 = unfiltered
            .groups
            .iter()
            .find(|group| group.value == "200")
            .unwrap();
        assert_eq!(unfiltered_200.count, 3);
        assert!((unfiltered_200.percentage - 75.0).abs() < f64::EPSILON);

        let report = field_stats_report(
            &store.entries,
            &FieldStatsFilter {
                field: "status".to_string(),
                value: None,
                source: Some("api.log".to_string()),
                from: Some("2026-12-16T10:00:00Z".to_string()),
                to: Some("2026-12-16T10:01:00Z".to_string()),
            },
        );

        assert_eq!(report.total_entries, 2);
        assert_eq!(report.total_groups, 2);
        assert!(report
            .groups
            .iter()
            .all(|group| (group.percentage - 50.0).abs() < f64::EPSILON));
        assert!(report
            .groups
            .iter()
            .flat_map(|group| &group.entries)
            .all(|entry| entry.source == "api.log"));
        assert!(report
            .groups
            .iter()
            .flat_map(|group| &group.entries)
            .all(|entry| entry.line_number == 2 || entry.line_number == 4));

        let no_filtered_matches = field_stats_report(
            &store.entries,
            &FieldStatsFilter {
                field: "status".to_string(),
                source: Some("missing.log".to_string()),
                ..FieldStatsFilter::default()
            },
        );
        assert!(no_filtered_matches.recognized);
        assert_eq!(no_filtered_matches.total_entries, 0);
        assert!(no_filtered_matches.groups.is_empty());

        let unknown_field = field_stats_report(
            &store.entries,
            &FieldStatsFilter {
                field: "missing".to_string(),
                ..FieldStatsFilter::default()
            },
        );
        assert!(!unknown_field.recognized);
    }

    #[test]
    fn field_value_filter_preserves_recognition_when_no_values_match() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, r#"{"status":200}"#);
        store.append_line("api.log", 2, r#"{"status":500}"#);

        let matching = field_stats_report(
            &store.entries,
            &FieldStatsFilter {
                field: "status".to_string(),
                value: Some("5".to_string()),
                ..FieldStatsFilter::default()
            },
        );
        assert!(matching.recognized);
        assert_eq!(matching.total_entries, 1);
        assert_eq!(matching.groups[0].value, "500");
        assert_eq!(matching.groups[0].percentage, 100.0);

        let no_matches = field_stats_report(
            &store.entries,
            &FieldStatsFilter {
                field: "status".to_string(),
                value: Some("missing".to_string()),
                ..FieldStatsFilter::default()
            },
        );
        assert!(no_matches.recognized);
        assert_eq!(no_matches.total_entries, 0);
        assert!(no_matches.groups.is_empty());
    }

    #[test]
    fn field_names_include_json_nested_and_text_key_value_fields() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"context":{"traceId":"trace-1"},"level":"INFO"}"#,
        );
        store.append_line(
            "worker.log",
            3,
            r#"INFO service=worker request_id="request 42" note='retrying now'"#,
        );

        assert_eq!(
            available_fields(&store.entries),
            vec![
                "context.traceId".to_string(),
                "level".to_string(),
                "note".to_string(),
                "request_id".to_string(),
                "service".to_string(),
            ]
        );
        assert_eq!(store.entries[1].fields["request_id"], "request 42");
        assert_eq!(store.entries[1].fields["note"], "retrying now");
    }
}
