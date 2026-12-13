//! Group repeated error-level log entries by normalized message.

use crate::log_diff::normalize_message;
use crate::LogEntry;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ErrorGroup {
    pub level: String,
    pub message: String,
    pub normalized_message: String,
    pub count: usize,
    pub first_id: usize,
}

#[derive(Default)]
struct Group {
    message: String,
    count: usize,
    first_id: usize,
}

pub fn error_groups(entries: &[LogEntry], source: Option<&str>) -> Vec<ErrorGroup> {
    let mut groups = BTreeMap::<(String, String), Group>::new();

    for entry in entries.iter().filter(|entry| {
        source.is_none_or(|source| entry.source == source)
            && entry
                .level
                .as_deref()
                .is_some_and(is_error_level)
    }) {
        let level = entry.level.as_deref().unwrap_or_default().trim().to_ascii_uppercase();
        let normalized_message = normalize_message(&entry.message);
        let group = groups
            .entry((level, normalized_message))
            .or_insert_with(|| Group {
                message: entry.message.clone(),
                count: 0,
                first_id: entry.id,
            });
        group.count += 1;
    }

    let mut groups = groups
        .into_iter()
        .map(|((level, normalized_message), group)| ErrorGroup {
            level,
            message: group.message,
            normalized_message,
            count: group.count,
            first_id: group.first_id,
        })
        .collect::<Vec<_>>();
    groups.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.level.cmp(&right.level))
            .then_with(|| left.normalized_message.cmp(&right.normalized_message))
    });
    groups
}

pub fn matches_error_group(entry: &LogEntry, level: &str, normalized_message: &str) -> bool {
    entry
        .level
        .as_deref()
        .is_some_and(|entry_level| entry_level.trim().eq_ignore_ascii_case(level))
        && is_error_level(level)
        && normalize_message(&entry.message) == normalized_message
}

fn is_error_level(level: &str) -> bool {
    matches!(
        level.trim().to_ascii_uppercase().as_str(),
        "ERROR" | "FATAL" | "CRITICAL"
    )
}

#[cfg(test)]
mod tests {
    use super::{error_groups, matches_error_group};
    use crate::LogStore;

    #[test]
    fn groups_only_error_levels_and_normalizes_dynamic_values() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"error","msg":"2026-12-10T10:00:00Z request 123 failed"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"ERROR","msg":"2026-12-11T11:00:00Z request 456 failed"}"#,
        );
        store.append_line("api.log", 3, r#"{"level":"WARN","msg":"request 789 failed"}"#);
        store.append_line("api.log", 4, r#"{"level":"FATAL","msg":"request 456 failed"}"#);

        let groups = error_groups(&store.entries, Some("api.log"));
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].level, "ERROR");
        assert_eq!(groups[0].normalized_message, "request <num> failed");
        assert_eq!(groups[0].count, 2);
        assert_eq!(groups[0].first_id, 0);
        assert_eq!(groups[1].level, "FATAL");
        assert_eq!(groups[1].count, 1);
    }

    #[test]
    fn group_match_is_exact_on_normalized_level_and_message() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, r#"{"level":"error","msg":"request 456 failed"}"#);
        let entry = &store.entries[0];

        assert!(matches_error_group(entry, "ERROR", "request <num> failed"));
        assert!(!matches_error_group(entry, "FATAL", "request <num> failed"));
        assert!(!matches_error_group(entry, "ERROR", "other failure"));
    }
}
