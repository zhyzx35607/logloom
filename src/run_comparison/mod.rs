//! 两次实际运行的按消息归组比较。
//!
//! 可选动态字段归一化仅覆盖 ISO/RFC3339 风格日期时间、`HH:MM:SS` 时间，
//! 以及 `request_id`、`traceId`、`correlation-id` 等命名字段后面的值。
//! 其他数字与消息内容保持原样，便于避免把有意义的差异合并。

use crate::time_navigation::{at_or_after, at_or_before, parse_timestamp};
use crate::{LogEntry, LogStore};
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::OnceLock;

/// 某条消息模式在两次运行间的变化。
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Added,
    Removed,
    Increased,
    Decreased,
    Unchanged,
}

impl ChangeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Increased => "increased",
            Self::Decreased => "decreased",
            Self::Unchanged => "unchanged",
        }
    }
}

/// 一种日志级别和消息模式的计数及原文位置。
#[derive(Clone, Debug, Serialize)]
pub struct RunComparisonGroup {
    pub kind: ChangeKind,
    pub level: Option<String>,
    /// 显示用样例，优先取右侧首行。
    pub message: String,
    /// 按当前归一化选项计算的分组消息。
    pub normalized_message: String,
    pub left_count: usize,
    pub right_count: usize,
    /// 完整日志行包含文件来源、行号和原文。
    pub left_entries: Vec<LogEntry>,
    pub right_entries: Vec<LogEntry>,
}

/// 比较统计及所有分组。
#[derive(Clone, Debug, Serialize)]
pub struct RunComparison {
    pub left_source: String,
    pub right_source: String,
    pub groups: Vec<RunComparisonGroup>,
    pub counts: ChangeCounts,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ChangeCounts {
    pub added: usize,
    pub removed: usize,
    pub increased: usize,
    pub decreased: usize,
    pub unchanged: usize,
}

/// A requested error-log time window and its matching entry count.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorWindow {
    /// Unix timestamp in seconds for the requested lower boundary.
    pub start: f64,
    /// Unix timestamp in seconds for the requested upper boundary.
    pub end: f64,
    pub duration_seconds: f64,
    pub count: usize,
}

/// A normalized error pattern compared across two time windows.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorWindowComparisonGroup {
    pub kind: ChangeKind,
    pub level: Option<String>,
    pub message: String,
    pub normalized_message: String,
    pub baseline_count: usize,
    pub incident_count: usize,
    pub baseline_per_minute: f64,
    pub incident_per_minute: f64,
    pub delta_per_minute: f64,
    pub baseline_entries: Vec<LogEntry>,
    pub incident_entries: Vec<LogEntry>,
}

/// Error counts and normalized groups for the baseline and incident windows.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorWindowComparison {
    pub baseline: ErrorWindow,
    pub incident: ErrorWindow,
    pub groups: Vec<ErrorWindowComparisonGroup>,
}

/// Compare ERROR/FATAL/CRITICAL entries in two inclusive time windows.
///
/// Date-only and minute-precision upper boundaries have their existing inclusive
/// filtering semantics reflected in `duration_seconds`.
pub fn compare_error_windows(
    entries: &[LogEntry],
    baseline_from: &str,
    baseline_to: &str,
    incident_from: &str,
    incident_to: &str,
) -> Result<ErrorWindowComparison, String> {
    let (baseline_start, baseline_end, baseline_duration) =
        parse_window_bounds("baseline", baseline_from, baseline_to)?;
    let (incident_start, incident_end, incident_duration) =
        parse_window_bounds("incident", incident_from, incident_to)?;

    let baseline_entries = entries
        .iter()
        .filter(|entry| is_error_level(entry.level.as_deref()))
        .filter(|entry| timestamp_in_window(entry, baseline_from, baseline_to))
        .cloned()
        .collect::<Vec<_>>();
    let incident_entries = entries
        .iter()
        .filter(|entry| is_error_level(entry.level.as_deref()))
        .filter(|entry| timestamp_in_window(entry, incident_from, incident_to))
        .cloned()
        .collect::<Vec<_>>();

    let comparison = compare_entries_with_sources(
        &baseline_entries,
        &incident_entries,
        "baseline",
        "incident",
        true,
    );
    let groups = comparison
        .groups
        .into_iter()
        .map(|group| {
            let baseline_count = group.left_count;
            let incident_count = group.right_count;
            let baseline_per_minute = per_minute_rate(baseline_count, baseline_duration);
            let incident_per_minute = per_minute_rate(incident_count, incident_duration);
            let kind = error_window_change_kind(
                baseline_count,
                incident_count,
                baseline_per_minute,
                incident_per_minute,
                baseline_duration,
                incident_duration,
            );
            ErrorWindowComparisonGroup {
                kind,
                level: group.level,
                message: group.message,
                normalized_message: group.normalized_message,
                baseline_count,
                incident_count,
                baseline_per_minute,
                incident_per_minute,
                delta_per_minute: incident_per_minute - baseline_per_minute,
                baseline_entries: group.left_entries,
                incident_entries: group.right_entries,
            }
        })
        .collect();

    Ok(ErrorWindowComparison {
        baseline: ErrorWindow {
            start: baseline_start,
            end: baseline_end,
            duration_seconds: baseline_duration,
            count: baseline_entries.len(),
        },
        incident: ErrorWindow {
            start: incident_start,
            end: incident_end,
            duration_seconds: incident_duration,
            count: incident_entries.len(),
        },
        groups,
    })
}

fn parse_window_bounds(name: &str, from: &str, to: &str) -> Result<(f64, f64, f64), String> {
    let start =
        parse_timestamp(from).ok_or_else(|| format!("参数 {name}_from 缺失或不是有效时间戳"))?;
    let end = parse_timestamp(to).ok_or_else(|| format!("参数 {name}_to 缺失或不是有效时间戳"))?;
    let effective_end = if to.len() == 10 {
        end + 86_400.0
    } else if to.len() == 16 && matches!(to.as_bytes().get(10), Some(b'T' | b't' | b' ')) {
        end + 60.0
    } else {
        end
    };
    if !at_or_before(from, to) {
        return Err(format!("参数 {name}_from 不能晚于 {name}_to"));
    }
    Ok((start, end, effective_end - start))
}

fn timestamp_in_window(entry: &LogEntry, from: &str, to: &str) -> bool {
    entry
        .timestamp
        .as_deref()
        .is_some_and(|timestamp| at_or_after(timestamp, from) && at_or_before(timestamp, to))
}

fn is_error_level(level: Option<&str>) -> bool {
    level.is_some_and(|level| {
        matches!(
            level.trim().to_ascii_uppercase().as_str(),
            "ERROR" | "FATAL" | "CRITICAL"
        )
    })
}

fn per_minute_rate(count: usize, duration_seconds: f64) -> f64 {
    if duration_seconds <= 0.0 {
        return 0.0;
    }
    let rate = count as f64 * 60.0 / duration_seconds;
    if rate.is_finite() {
        rate
    } else {
        f64::MAX
    }
}

fn error_window_change_kind(
    baseline_count: usize,
    incident_count: usize,
    baseline_per_minute: f64,
    incident_per_minute: f64,
    baseline_duration: f64,
    incident_duration: f64,
) -> ChangeKind {
    match (baseline_count, incident_count) {
        (0, _) => ChangeKind::Added,
        (_, 0) => ChangeKind::Removed,
        _ if baseline_duration <= 0.0 || incident_duration <= 0.0 => {
            match incident_count.cmp(&baseline_count) {
                std::cmp::Ordering::Greater => ChangeKind::Increased,
                std::cmp::Ordering::Less => ChangeKind::Decreased,
                std::cmp::Ordering::Equal => ChangeKind::Unchanged,
            }
        }
        _ if incident_per_minute > baseline_per_minute => ChangeKind::Increased,
        _ if incident_per_minute < baseline_per_minute => ChangeKind::Decreased,
        _ => ChangeKind::Unchanged,
    }
}

/// 比较两份已经载入的日志。`normalize_dynamic` 开启时只归一化常见时间和请求/追踪 ID。
pub fn compare_stores_with_normalization(
    left: &LogStore,
    right: &LogStore,
    normalize_dynamic: bool,
) -> RunComparison {
    let left_source = left
        .entries
        .first()
        .map_or_else(|| "左侧日志".to_string(), |entry| entry.source.clone());
    let right_source = right
        .entries
        .first()
        .map_or_else(|| "右侧日志".to_string(), |entry| entry.source.clone());
    compare_entries_with_sources(
        &left.entries,
        &right.entries,
        left_source,
        right_source,
        normalize_dynamic,
    )
}

/// 从两个文件读取并比较实际日志，保留路径和原始行号。
pub fn compare_files_with_normalization(
    left_path: impl AsRef<Path>,
    right_path: impl AsRef<Path>,
    normalize_dynamic: bool,
) -> io::Result<RunComparison> {
    let left_path = left_path.as_ref();
    let right_path = right_path.as_ref();
    let mut left = LogStore::new();
    let mut right = LogStore::new();
    left.load_path(left_path)?;
    right.load_path(right_path)?;
    Ok(compare_entries_with_sources(
        &left.entries,
        &right.entries,
        left_path.display().to_string(),
        right_path.display().to_string(),
        normalize_dynamic,
    ))
}

/// `compare_files_with_normalization` 的简短名称。
pub fn compare_files(
    left_path: impl AsRef<Path>,
    right_path: impl AsRef<Path>,
    normalize_dynamic: bool,
) -> io::Result<RunComparison> {
    compare_files_with_normalization(left_path, right_path, normalize_dynamic)
}

/// 对比任意两组解析后的行，可供 CLI 与网页/API 入口共用。
pub fn compare_entries_with_sources(
    left: &[LogEntry],
    right: &[LogEntry],
    left_source: impl Into<String>,
    right_source: impl Into<String>,
    normalize_dynamic: bool,
) -> RunComparison {
    let left_patterns = patterns(left, normalize_dynamic);
    let right_patterns = patterns(right, normalize_dynamic);
    let mut keys = left_patterns
        .keys()
        .chain(right_patterns.keys())
        .cloned()
        .collect::<Vec<_>>();
    keys.sort();
    keys.dedup();

    let mut result = RunComparison {
        left_source: left_source.into(),
        right_source: right_source.into(),
        groups: Vec::with_capacity(keys.len()),
        counts: ChangeCounts::default(),
    };

    for (level, normalized_message) in keys {
        let left_entries = left_patterns.get(&(level.clone(), normalized_message.clone()));
        let right_entries = right_patterns.get(&(level.clone(), normalized_message.clone()));
        let left_entries = left_entries.cloned().unwrap_or_default();
        let right_entries = right_entries.cloned().unwrap_or_default();
        let left_count = left_entries.len();
        let right_count = right_entries.len();
        let kind = match (left_count, right_count) {
            (0, _) => ChangeKind::Added,
            (_, 0) => ChangeKind::Removed,
            (left, right) if right > left => ChangeKind::Increased,
            (left, right) if right < left => ChangeKind::Decreased,
            _ => ChangeKind::Unchanged,
        };
        match kind {
            ChangeKind::Added => result.counts.added += 1,
            ChangeKind::Removed => result.counts.removed += 1,
            ChangeKind::Increased => result.counts.increased += 1,
            ChangeKind::Decreased => result.counts.decreased += 1,
            ChangeKind::Unchanged => result.counts.unchanged += 1,
        }
        let message = right_entries
            .first()
            .or_else(|| left_entries.first())
            .map_or_else(String::new, |entry| entry.message.clone());
        result.groups.push(RunComparisonGroup {
            kind,
            level,
            message,
            normalized_message,
            left_count,
            right_count,
            left_entries,
            right_entries,
        });
    }
    result
}

type GroupKey = (Option<String>, String);

fn patterns(entries: &[LogEntry], normalize_dynamic: bool) -> BTreeMap<GroupKey, Vec<LogEntry>> {
    let mut result = BTreeMap::new();
    for entry in entries {
        let key = (
            entry
                .level
                .as_deref()
                .map(|level| level.trim().to_lowercase()),
            normalize_message(&entry.message, normalize_dynamic),
        );
        result
            .entry(key)
            .or_insert_with(Vec::new)
            .push(entry.clone());
    }
    result
}

fn normalize_message(message: &str, normalize_dynamic: bool) -> String {
    let mut normalized = message.to_lowercase();
    if normalize_dynamic {
        normalized = timestamp_regex()
            .replace_all(&normalized, "<时间>")
            .into_owned();
        normalized = time_regex().replace_all(&normalized, "<时间>").into_owned();
        normalized = request_id_regex()
            .replace_all(&normalized, "$1<请求编号>")
            .into_owned();
    }
    normalized.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn timestamp_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r"\b\d{4}-\d{2}-\d{2}(?:[t ]\d{2}:\d{2}:\d{2}(?:[.,]\d+)?(?:z|[+-]\d{2}:?\d{2})?)?\b",
        )
        .expect("时间戳正则表达式有效")
    })
}

fn time_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"\b\d{2}:\d{2}:\d{2}(?:[.,]\d+)?\b").expect("时间正则表达式有效")
    })
}

fn request_id_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r#"(?i)\b((?:request|req|trace|correlation|span)[ _-]?id\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[a-z0-9][a-z0-9._:-]*)"#,
        )
        .expect("请求编号正则表达式有效")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(source: &str, rows: &[(&str, &str)]) -> Vec<LogEntry> {
        let mut store = LogStore::new();
        for (index, (level, message)) in rows.iter().enumerate() {
            store.append_line(source, index + 1, format!("{} {}", level, message));
        }
        store.entries
    }

    fn timestamped_entries(rows: &[(&str, Option<&str>, &str, &str)]) -> Vec<LogEntry> {
        rows.iter()
            .enumerate()
            .map(|(index, (source, timestamp, level, message))| LogEntry {
                id: index + 1,
                source: (*source).to_string(),
                line_number: index + 10,
                timestamp: timestamp.map(str::to_string),
                level: Some((*level).to_string()),
                message: (*message).to_string(),
                raw: format!("{level} {message}"),
                fields: BTreeMap::new(),
            })
            .collect()
    }

    #[test]
    fn classifies_count_changes_and_keeps_locations() {
        let left = entries(
            "before.log",
            &[("ERROR", "gone"), ("WARN", "more"), ("INFO", "same")],
        );
        let right = entries(
            "after.log",
            &[
                ("ERROR", "new"),
                ("WARN", "more"),
                ("WARN", "more"),
                ("INFO", "same"),
            ],
        );
        let comparison =
            compare_entries_with_sources(&left, &right, "before.log", "after.log", false);
        assert_eq!(comparison.counts.added, 1);
        assert_eq!(comparison.counts.removed, 1);
        assert_eq!(comparison.counts.increased, 1);
        assert_eq!(comparison.counts.unchanged, 1);
        let more = comparison
            .groups
            .iter()
            .find(|group| group.message == "WARN more")
            .unwrap();
        assert_eq!((more.left_count, more.right_count), (1, 2));
        assert_eq!(more.right_entries[1].line_number, 3);
        assert_eq!(more.right_entries[1].source, "after.log");
    }

    #[test]
    fn dynamic_fields_are_optional_and_other_numbers_stay_distinct() {
        let left = entries(
            "before.log",
            &[(
                "ERROR",
                "request_id=abc failed for item 41 at 2025-04-05T12:30:10Z",
            )],
        );
        let right = entries(
            "after.log",
            &[(
                "ERROR",
                "request_id=xyz failed for item 41 at 2025-04-05T12:31:11Z",
            )],
        );
        let normalized = compare_entries_with_sources(&left, &right, "before", "after", true);
        assert_eq!(normalized.counts.unchanged, 1);
        let exact = compare_entries_with_sources(&left, &right, "before", "after", false);
        assert_eq!(exact.counts.added, 1);
        assert_eq!(exact.counts.removed, 1);

        let changed_number = entries(
            "other.log",
            &[(
                "ERROR",
                "request_id=def failed for item 42 at 2025-04-05T12:32:11Z",
            )],
        );
        let number_result =
            compare_entries_with_sources(&left, &changed_number, "before", "other", true);
        assert_eq!(number_result.counts.added, 1);
        assert_eq!(number_result.counts.removed, 1);
    }

    #[test]
    fn groups_non_ascii_case_variants_together() {
        let left = entries("before.log", &[("ERROR", "Äußerer Fehler")]);
        let right = entries("after.log", &[("ERROR", "äußerer FEHLER")]);

        let comparison = compare_entries_with_sources(&left, &right, "before", "after", false);

        assert_eq!(comparison.counts.unchanged, 1);
        assert_eq!(comparison.groups.len(), 1);
        assert_eq!(
            comparison.groups[0].normalized_message,
            "error äußerer fehler"
        );
    }

    #[test]
    fn error_windows_compare_normalized_rates_and_keep_original_entries() {
        let entries = timestamped_entries(&[
            (
                "app.log",
                Some("2025-04-05T10:00:00Z"),
                "ERROR",
                "request_id=base-a connection failed",
            ),
            (
                "app.log",
                Some("2025-04-05T10:02:00Z"),
                "error",
                "request_id=base-b connection failed",
            ),
            (
                "app.log",
                Some("2025-04-05T10:01:00Z"),
                "INFO",
                "request_id=ignored connection failed",
            ),
            (
                "other.log",
                Some("2025-04-05T11:00:00Z"),
                "ERROR",
                "request_id=incident-a connection failed",
            ),
            (
                "other.log",
                Some("2025-04-05T11:00:30Z"),
                "ERROR",
                "request_id=incident-b connection failed",
            ),
            (
                "other.log",
                Some("2025-04-05T11:01:00Z"),
                "ERROR",
                "request_id=incident-c connection failed",
            ),
            (
                "other.log",
                Some("2025-04-05T11:00:30Z"),
                "WARN",
                "connection failed",
            ),
            (
                "other.log",
                None,
                "CRITICAL",
                "untimestamped connection failed",
            ),
        ]);

        let comparison = compare_error_windows(
            &entries,
            "2025-04-05T10:00:00Z",
            "2025-04-05T10:02:00Z",
            "2025-04-05T11:00:00Z",
            "2025-04-05T11:01:00Z",
        )
        .unwrap();

        assert_eq!(comparison.baseline.count, 2);
        assert_eq!(comparison.incident.count, 3);
        assert_eq!(comparison.baseline.duration_seconds, 120.0);
        assert_eq!(comparison.incident.duration_seconds, 60.0);
        assert_eq!(comparison.groups.len(), 1);
        let group = &comparison.groups[0];
        assert_eq!(group.kind, ChangeKind::Increased);
        assert_eq!(group.level.as_deref(), Some("error"));
        assert_eq!(group.baseline_count, 2);
        assert_eq!(group.incident_count, 3);
        assert_eq!(group.baseline_per_minute, 1.0);
        assert_eq!(group.incident_per_minute, 3.0);
        assert_eq!(group.delta_per_minute, 2.0);
        assert_eq!(group.baseline_entries[0].line_number, 10);
        assert_eq!(group.incident_entries[0].source, "other.log");
        assert_eq!(
            group.normalized_message,
            "request_id=<请求编号> connection failed"
        );
    }

    #[test]
    fn error_windows_preserve_inclusive_date_boundaries_and_validate_ranges() {
        let entries = timestamped_entries(&[
            (
                "app.log",
                Some("2025-04-05T23:59:59Z"),
                "FATAL",
                "last second",
            ),
            (
                "app.log",
                Some("2025-04-06T00:00:00Z"),
                "CRITICAL",
                "next day",
            ),
        ]);

        let comparison = compare_error_windows(
            &entries,
            "2025-04-05",
            "2025-04-05",
            "2025-04-06",
            "2025-04-06",
        )
        .unwrap();

        assert_eq!(comparison.baseline.count, 1);
        assert_eq!(comparison.incident.count, 1);
        assert_eq!(comparison.baseline.duration_seconds, 86_400.0);
        assert!(compare_error_windows(
            &entries,
            "invalid",
            "2025-04-05",
            "2025-04-06",
            "2025-04-06",
        )
        .is_err());
        assert!(compare_error_windows(
            &entries,
            "2025-04-06",
            "2025-04-05",
            "2025-04-06",
            "2025-04-06",
        )
        .is_err());
    }

    #[test]
    fn error_windows_classify_by_rate_and_mark_zero_baselines_as_added() {
        let mut rows = vec![
            (
                "incident.log",
                Some("2025-04-05T11:00:00Z"),
                "ERROR",
                "same rate",
            ),
            (
                "incident.log",
                Some("2025-04-05T11:00:10Z"),
                "ERROR",
                "higher rate",
            ),
            (
                "incident.log",
                Some("2025-04-05T11:00:20Z"),
                "ERROR",
                "higher rate",
            ),
            (
                "incident.log",
                Some("2025-04-05T11:00:30Z"),
                "ERROR",
                "new pattern",
            ),
            (
                "baseline.log",
                Some("2025-04-05T10:00:00Z"),
                "ERROR",
                "removed pattern",
            ),
        ];
        rows.extend((0..10).map(|_| {
            (
                "baseline.log",
                Some("2025-04-05T10:00:00Z"),
                "ERROR",
                "same rate",
            )
        }));
        rows.extend((0..4).map(|_| {
            (
                "baseline.log",
                Some("2025-04-05T10:00:00Z"),
                "ERROR",
                "higher rate",
            )
        }));
        let entries = timestamped_entries(&rows);

        let comparison = compare_error_windows(
            &entries,
            "2025-04-05T10:00",
            "2025-04-05T10:09",
            "2025-04-05T11:00",
            "2025-04-05T11:00",
        )
        .unwrap();

        assert_eq!(comparison.baseline.duration_seconds, 600.0);
        assert_eq!(comparison.incident.duration_seconds, 60.0);

        let same_rate = comparison
            .groups
            .iter()
            .find(|group| group.normalized_message == "same rate")
            .unwrap();
        assert_eq!(same_rate.kind, ChangeKind::Unchanged);
        assert_eq!(
            (same_rate.baseline_count, same_rate.incident_count),
            (10, 1)
        );
        assert_eq!(same_rate.baseline_per_minute, 1.0);
        assert_eq!(same_rate.incident_per_minute, 1.0);
        assert_eq!(same_rate.delta_per_minute, 0.0);

        let higher_rate = comparison
            .groups
            .iter()
            .find(|group| group.normalized_message == "higher rate")
            .unwrap();
        assert_eq!(higher_rate.kind, ChangeKind::Increased);
        assert_eq!(
            (higher_rate.baseline_count, higher_rate.incident_count),
            (4, 2)
        );
        assert_eq!(higher_rate.baseline_per_minute, 0.4);
        assert_eq!(higher_rate.incident_per_minute, 2.0);
        assert_eq!(higher_rate.delta_per_minute, 1.6);

        let added = comparison
            .groups
            .iter()
            .find(|group| group.normalized_message == "new pattern")
            .unwrap();
        assert_eq!(added.kind, ChangeKind::Added);
        assert_eq!(added.baseline_count, 0);
        assert!(added.incident_per_minute > 0.0);

        let removed = comparison
            .groups
            .iter()
            .find(|group| group.normalized_message == "removed pattern")
            .unwrap();
        assert_eq!(removed.kind, ChangeKind::Removed);
        assert_eq!(removed.incident_count, 0);
        assert!(removed.delta_per_minute < 0.0);
    }
}
