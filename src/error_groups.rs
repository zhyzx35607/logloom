//! Group repeated error-level log entries by normalized exception and message.

use crate::LogEntry;
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::time_navigation::{at_or_after, at_or_before, parse_timestamp};

#[derive(Clone, Debug, Serialize)]
pub struct ErrorGroup {
    pub level: String,
    pub error_type: String,
    pub message: String,
    /// 分组身份使用的小写错误类型。
    #[serde(skip)]
    pub normalized_type: String,
    /// 分组身份使用的规范化消息正文。
    #[serde(skip)]
    pub normalized_body: String,
    pub normalized_message: String,
    pub count: usize,
    pub first_id: usize,
    pub last_id: usize,
    pub first_timestamp: Option<String>,
    pub last_timestamp: Option<String>,
    /// The service represented by this group when every entry has one service.
    /// A group containing entries from multiple services has `None` here and
    /// exposes all values through [`ErrorGroup::services`].
    pub service: Option<String>,
    /// Distinct service values in entry order. This keeps cross-service groups
    /// useful while preserving a compact singular `service` field for filtered
    /// reports.
    pub services: Vec<String>,
    pub first_source: String,
    pub first_line_number: usize,
    pub last_source: String,
    pub last_line_number: usize,
    pub entries: Vec<LogEntry>,
}

/// Filters applied before error fingerprints are grouped.
///
/// Time bounds use the same inclusive semantics as [`crate::LogStore::search`].
/// A service is read from either a `service` or `service.name` JSON field and
/// compared case-insensitively.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorGroupFilter {
    pub source: Option<String>,
    pub service: Option<String>,
    pub level: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// A filtered error summary suitable for JSON responses and CLI exports.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorGroupReport {
    /// Number of fingerprints in `groups`, retained for API responses that use
    /// the existing `{"total": ..., "groups": ...}` shape.
    pub total: usize,
    pub total_groups: usize,
    /// Number of error entries contributing to all groups.
    pub total_entries: usize,
    pub groups: Vec<ErrorGroup>,
}

#[derive(Default)]
struct Group {
    entries: Vec<LogEntry>,
}

pub fn error_groups(entries: &[LogEntry], source: Option<&str>) -> Vec<ErrorGroup> {
    let entries = entries
        .iter()
        .filter(|entry| source.is_none_or(|source| entry.source == source))
        .cloned()
        .collect::<Vec<_>>();
    build_error_groups(&entries)
}

/// Return error entries matching `filter` in their original order.
///
/// Filtering occurs before grouping so that counts and first/last locations
/// describe exactly the selected time window, level, and service.
pub fn filter_error_entries(entries: &[LogEntry], filter: &ErrorGroupFilter) -> Vec<LogEntry> {
    entries
        .iter()
        .filter(|entry| matches_error_filter(entry, filter))
        .cloned()
        .collect()
}

/// Group error entries after applying a time, level, source, and service filter.
pub fn error_groups_with_filter(
    entries: &[LogEntry],
    filter: &ErrorGroupFilter,
) -> Vec<ErrorGroup> {
    let filtered = filter_error_entries(entries, filter);
    build_error_groups(&filtered)
}

/// Build a filtered error summary with aggregate counts and source locations.
pub fn error_group_report(entries: &[LogEntry], filter: &ErrorGroupFilter) -> ErrorGroupReport {
    let groups = error_groups_with_filter(entries, filter);
    let total_entries = groups.iter().map(|group| group.count).sum();
    let total_groups = groups.len();
    ErrorGroupReport {
        total: total_groups,
        total_groups,
        total_entries,
        groups,
    }
}

fn build_error_groups(entries: &[LogEntry]) -> Vec<ErrorGroup> {
    let mut groups = BTreeMap::<(String, String, String), Group>::new();

    for entry in entries
        .iter()
        .filter(|entry| entry.level.as_deref().is_some_and(is_error_level))
    {
        let level = entry
            .level
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        let (error_type, message_body) = error_type_and_body(entry);
        let normalized_body = normalize_message(&message_body);
        let normalized_type = error_type.to_ascii_lowercase();
        let group = groups
            .entry((level, normalized_type, normalized_body))
            .or_default();
        group.entries.push(entry.clone());
    }

    let mut groups = groups
        .into_iter()
        .map(|((level, normalized_type, normalized_body), mut group)| {
            group.entries.sort_by_key(|entry| entry.id);
            let first = group
                .entries
                .first()
                .expect("groups are created from an entry");
            let last = group
                .entries
                .last()
                .expect("groups are created from an entry");
            let (error_type, _) = error_type_and_body(first);
            let services = distinct_services(&group.entries);
            let service = (services.len() == 1).then(|| services[0].clone());
            let first_timestamp = timestamp_extreme(&group.entries, true);
            let last_timestamp = timestamp_extreme(&group.entries, false);
            ErrorGroup {
                level,
                error_type,
                message: first.message.clone(),
                normalized_message: group_signature(&normalized_type, &normalized_body),
                normalized_type,
                normalized_body,
                count: group.entries.len(),
                first_id: first.id,
                last_id: last.id,
                first_timestamp,
                last_timestamp,
                service,
                services,
                first_source: first.source.clone(),
                first_line_number: first.line_number,
                last_source: last.source.clone(),
                last_line_number: last.line_number,
                entries: group.entries,
            }
        })
        .collect::<Vec<_>>();
    groups.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.level.cmp(&right.level))
            .then_with(|| left.error_type.cmp(&right.error_type))
            .then_with(|| left.normalized_message.cmp(&right.normalized_message))
    });
    groups
}

fn timestamp_extreme(entries: &[LogEntry], earliest: bool) -> Option<String> {
    let timestamps = entries.iter().filter_map(|entry| {
        entry
            .timestamp
            .as_deref()
            .and_then(|timestamp| parse_timestamp(timestamp).map(|instant| (instant, timestamp)))
    });
    let selected = if earliest {
        timestamps.min_by(|(left, _), (right, _)| left.total_cmp(right))
    } else {
        timestamps.max_by(|(left, _), (right, _)| left.total_cmp(right))
    };
    selected.map(|(_, timestamp)| timestamp.to_string())
}

fn matches_error_filter(entry: &LogEntry, filter: &ErrorGroupFilter) -> bool {
    if !entry.level.as_deref().is_some_and(is_error_level) {
        return false;
    }
    if filter
        .source
        .as_deref()
        .filter(|source| !source.trim().is_empty())
        .is_some_and(|source| entry.source != source)
    {
        return false;
    }
    if filter
        .level
        .as_deref()
        .filter(|level| !level.trim().is_empty())
        .is_some_and(|level| {
            !entry
                .level
                .as_deref()
                .is_some_and(|entry_level| entry_level.trim().eq_ignore_ascii_case(level.trim()))
        })
    {
        return false;
    }
    if filter
        .service
        .as_deref()
        .filter(|service| !service.trim().is_empty())
        .is_some_and(|service| !entry_has_service(entry, service.trim()))
    {
        return false;
    }
    if filter.from.as_deref().is_some_and(|from| {
        entry
            .timestamp
            .as_deref()
            .is_none_or(|timestamp| !at_or_after(timestamp, from))
    }) {
        return false;
    }
    if filter.to.as_deref().is_some_and(|to| {
        entry
            .timestamp
            .as_deref()
            .is_none_or(|timestamp| !at_or_before(timestamp, to))
    }) {
        return false;
    }
    true
}

fn entry_has_service(entry: &LogEntry, service: &str) -> bool {
    entry.fields.iter().any(|(key, value)| {
        is_service_field(key)
            && !value.trim().is_empty()
            && value.trim().eq_ignore_ascii_case(service)
    })
}

fn distinct_services(entries: &[LogEntry]) -> Vec<String> {
    let mut services = Vec::new();
    for entry in entries {
        let Some(service) = service_for_entry(entry) else {
            continue;
        };
        if !services
            .iter()
            .any(|known: &String| known.eq_ignore_ascii_case(service))
        {
            services.push(service.to_string());
        }
    }
    services
}

fn service_for_entry(entry: &LogEntry) -> Option<&str> {
    entry
        .fields
        .iter()
        .filter(|(key, _)| is_service_field(key))
        .map(|(_, value)| value.trim())
        .find(|value| !value.is_empty())
}

fn is_service_field(key: &str) -> bool {
    key.eq_ignore_ascii_case("service") || key.eq_ignore_ascii_case("service.name")
}

pub fn matches_error_group(entry: &LogEntry, level: &str, normalized_message: &str) -> bool {
    entry
        .level
        .as_deref()
        .is_some_and(|entry_level| entry_level.trim().eq_ignore_ascii_case(level))
        && is_error_level(level)
        && error_group_signature(entry) == normalized_message
}

fn error_group_signature(entry: &LogEntry) -> String {
    let (error_type, message_body) = error_type_and_body(entry);
    group_signature(
        &error_type.to_ascii_lowercase(),
        &normalize_message(&message_body),
    )
}

fn group_signature(error_type: &str, normalized_body: &str) -> String {
    if error_type.is_empty() {
        normalized_body.to_string()
    } else {
        format!("{error_type}: {normalized_body}")
    }
}

fn error_type_and_body(entry: &LogEntry) -> (String, String) {
    let error_type = structured_error_type(entry).or_else(|| {
        exception_prefix_regex()
            .captures(&entry.message)
            .and_then(|captures| captures.name("type"))
            .map(|capture| capture.as_str().to_string())
    });
    let Some(error_type) = error_type else {
        return (String::new(), entry.message.clone());
    };
    let body = exception_prefix_regex()
        .captures(&entry.message)
        .filter(|captures| {
            captures
                .name("type")
                .is_some_and(|capture| capture.as_str().eq_ignore_ascii_case(&error_type))
        })
        .and_then(|captures| captures.name("body"))
        .map_or_else(
            || entry.message.clone(),
            |capture| capture.as_str().to_string(),
        );
    (error_type, body)
}

fn structured_error_type(entry: &LogEntry) -> Option<String> {
    [
        "exception.type",
        "exception_type",
        "exception.class",
        "error.type",
        "error_type",
        "error.class",
    ]
    .iter()
    .find_map(|candidate| {
        entry
            .fields
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(candidate))
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    })
}

fn normalize_message(message: &str) -> String {
    let mut normalized = timestamp_regex()
        .replace_all(message, "<timestamp>")
        .into_owned();
    normalized = time_regex()
        .replace_all(&normalized, "<timestamp>")
        .into_owned();
    normalized = request_id_regex()
        .replace_all(&normalized, "${prefix}<request_id>")
        .into_owned();
    normalized = request_number_regex()
        .replace_all(&normalized, "$1<request_id>")
        .into_owned();
    normalized
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn timestamp_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r"(?i)\b\d{4}-\d{2}-\d{2}(?:[t ]\d{2}:\d{2}:\d{2}(?:[.,]\d+)?(?:z|[+-]\d{2}:?\d{2})?)?\b",
        )
        .expect("valid timestamp regex")
    })
}

fn time_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX
        .get_or_init(|| Regex::new(r"\b\d{2}:\d{2}:\d{2}(?:[.,]\d+)?\b").expect("valid time regex"))
}

fn request_id_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(?P<prefix>(?:request|req|trace|correlation|span)[ _-]?id\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[a-z0-9][a-z0-9._:-]*)"#,
        )
        .expect("valid request ID regex")
    })
}

fn request_number_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"(?i)\b((?:request|req|trace)\s*(?:#|:|=)?\s+)#?\d+\b")
            .expect("valid request number regex")
    })
}

fn exception_prefix_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r"(?i)^\s*(?P<type>(?:[A-Za-z_$][A-Za-z0-9_$]*\.)*[A-Za-z_$][A-Za-z0-9_$]*(?:Exception|Error|Throwable|Failure|Fault|Problem|Warning|Interrupt|Exit|Signal|Assertion|Timeout|Cancelled|Panic))(?::\s*|\s+|$)(?P<body>.*)$",
        )
        .expect("valid exception prefix regex")
    })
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
    fn groups_only_error_levels_and_normalizes_identifiable_dynamic_values() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-10T10:00:00Z","level":"error","msg":"ValueError: request_id=req-123 failed on item 41"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-11T11:00:00Z","level":"ERROR","msg":"ValueError: request_id=req-456 failed on item 41"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"level":"ERROR","msg":"ValueError: request_id=req-456 failed on item 42"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"level":"WARN","msg":"request_id=req-789 failed"}"#,
        );
        store.append_line(
            "api.log",
            5,
            r#"{"level":"FATAL","msg":"RuntimeError: request_id=req-456 failed"}"#,
        );

        let groups = error_groups(&store.entries, Some("api.log"));
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].level, "ERROR");
        assert_eq!(groups[0].error_type, "ValueError");
        assert_eq!(
            groups[0].normalized_message,
            "valueerror: request_id=<request_id> failed on item 41"
        );
        assert_eq!(groups[0].count, 2);
        assert_eq!(groups[0].first_id, 0);
        assert_eq!(groups[0].last_id, 1);
        assert_eq!(
            groups[0].first_timestamp.as_deref(),
            Some("2026-12-10T10:00:00Z")
        );
        assert_eq!(
            groups[0].last_timestamp.as_deref(),
            Some("2026-12-11T11:00:00Z")
        );
        assert_eq!(groups[0].entries.len(), 2);
        assert_eq!(
            groups[1].normalized_message,
            "valueerror: request_id=<request_id> failed on item 42"
        );
        assert_eq!(groups[2].level, "FATAL");
        assert_eq!(groups[2].error_type, "RuntimeError");
    }

    #[test]
    fn aggregate_timestamps_follow_chronology_not_input_order() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-14T10:00:05Z","level":"ERROR","msg":"connection failed request_id=one"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","msg":"connection failed request_id=two"}"#,
        );

        let groups = error_groups(&store.entries, None);

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].first_id, 0);
        assert_eq!(groups[0].last_id, 1);
        assert_eq!(
            groups[0].first_timestamp.as_deref(),
            Some("2026-12-14T10:00:00Z")
        );
        assert_eq!(
            groups[0].last_timestamp.as_deref(),
            Some("2026-12-14T10:00:05Z")
        );
    }

    #[test]
    fn structured_exception_type_is_part_of_the_group_signature() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"ERROR","error_type":"ValueError","msg":"invalid item 27"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"ERROR","error_type":"TypeError","msg":"invalid item 27"}"#,
        );
        let groups = error_groups(&store.entries, None);

        assert_eq!(groups.len(), 2);
        assert_ne!(groups[0].normalized_message, groups[1].normalized_message);
        assert!(groups.iter().all(|group| group.count == 1));
    }

    #[test]
    fn normalizes_explicit_request_numbers_but_preserves_business_numbers() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"ERROR","msg":"ValueError: request 41 failed for order 10"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"ERROR","msg":"ValueError: request 42 failed for order 10"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"level":"ERROR","msg":"ValueError: order 41 failed"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"level":"ERROR","msg":"ValueError: order 42 failed"}"#,
        );
        store.append_line(
            "api.log",
            5,
            r#"{"level":"ERROR","msg":"ValueError: request failed for order 41"}"#,
        );

        let groups = error_groups(&store.entries, None);

        assert_eq!(groups.len(), 4);
        let request_group = groups
            .iter()
            .find(|group| group.normalized_message.contains("request <request_id>"))
            .expect("request numbers form a group");
        assert_eq!(request_group.count, 2);
        assert!(groups
            .iter()
            .any(|group| { group.normalized_message == "valueerror: order 41 failed" }));
        assert!(groups
            .iter()
            .any(|group| { group.normalized_message == "valueerror: order 42 failed" }));
        assert!(groups.iter().any(|group| {
            group.normalized_message == "valueerror: request failed for order 41"
        }));
    }

    #[test]
    fn representative_exception_type_uses_the_lowest_entry_id() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"ERROR","msg":"valueerror: request_id=first failed"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"ERROR","msg":"ValueError: request_id=second failed"}"#,
        );
        let entries = store.entries.iter().rev().cloned().collect::<Vec<_>>();

        let groups = error_groups(&entries, None);

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].error_type, "valueerror");
        assert_eq!(groups[0].message, store.entries[0].message);
        assert_eq!(groups[0].first_id, 0);
    }

    #[test]
    fn group_match_is_exact_on_level_type_and_normalized_message() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"error","msg":"ValueError: request 456 failed for item 41"}"#,
        );
        let entry = &store.entries[0];

        assert!(matches_error_group(
            entry,
            "ERROR",
            "valueerror: request <request_id> failed for item 41"
        ));
        assert!(!matches_error_group(
            entry,
            "ERROR",
            "typeerror: request <request_id> failed for item 41"
        ));
        assert!(!matches_error_group(
            entry,
            "FATAL",
            "valueerror: request <request_id> failed for item 41"
        ));
        assert!(!matches_error_group(
            entry,
            "ERROR",
            "valueerror: request <request_id> failed for item 42"
        ));
    }
}
