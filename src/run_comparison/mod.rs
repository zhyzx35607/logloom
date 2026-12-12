//! 两次实际运行的按消息归组比较。
//!
//! 可选动态字段归一化仅覆盖 ISO/RFC3339 风格日期时间、`HH:MM:SS` 时间，
//! 以及 `request_id`、`traceId`、`correlation-id` 等命名字段后面的值。
//! 其他数字与消息内容保持原样，便于避免把有意义的差异合并。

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
}
