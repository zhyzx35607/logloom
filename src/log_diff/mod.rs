//! 对比两个日志来源中的消息模式。

use crate::LogStore;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DiffEntry {
    pub id: usize,
    pub line_number: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DiffItem {
    /// 两侧用于阅读的原始消息样例。
    pub message: String,
    /// 统一大小写后的日志级别；无级别记录为 `None`。
    pub normalized_level: Option<String>,
    /// 去除时间戳、数字并统一大小写和空白后的消息分组键。
    pub normalized_message: String,
    pub left_count: usize,
    pub right_count: usize,
    pub left_entries: Vec<DiffEntry>,
    pub right_entries: Vec<DiffEntry>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct DiffSummary {
    pub left_source: String,
    pub right_source: String,
    pub added: Vec<DiffItem>,
    pub removed: Vec<DiffItem>,
    pub changed: Vec<DiffItem>,
}

#[derive(Default)]
struct Pattern {
    message: String,
    entries: Vec<DiffEntry>,
}

/// 按规范化消息比较两个来源，并返回模式计数及原始日志位置。
///
/// 双方都存在且计数差至少为 2、较多一侧至少为另一侧两倍时，归为数量变化。
pub fn compare_sources(store: &LogStore, left_source: &str, right_source: &str) -> DiffSummary {
    let left = patterns_for_source(store, left_source);
    let right = patterns_for_source(store, right_source);
    let mut keys = left.keys().chain(right.keys()).cloned().collect::<Vec<_>>();
    keys.sort();
    keys.dedup();

    let mut summary = DiffSummary {
        left_source: left_source.to_string(),
        right_source: right_source.to_string(),
        added: Vec::new(),
        removed: Vec::new(),
        changed: Vec::new(),
    };

    for key in keys {
        let left_pattern = left.get(&key);
        let right_pattern = right.get(&key);
        let left_count = left_pattern.map_or(0, |pattern| pattern.entries.len());
        let right_count = right_pattern.map_or(0, |pattern| pattern.entries.len());
        let (normalized_level, normalized_message) = key;
        let item = DiffItem {
            message: right_pattern
                .or(left_pattern)
                .map_or_else(String::new, |pattern| pattern.message.clone()),
            normalized_level,
            normalized_message,
            left_count,
            right_count,
            left_entries: left_pattern.map_or_else(Vec::new, |pattern| pattern.entries.clone()),
            right_entries: right_pattern.map_or_else(Vec::new, |pattern| pattern.entries.clone()),
        };

        match (left_count, right_count) {
            (0, _) => summary.added.push(item),
            (_, 0) => summary.removed.push(item),
            (left, right) if significant_change(left, right) => summary.changed.push(item),
            _ => {}
        }
    }

    summary.added.sort_by(sort_diff_items);
    summary.removed.sort_by(sort_diff_items);
    summary.changed.sort_by(sort_diff_items);
    summary
}

fn patterns_for_source(
    store: &LogStore,
    source: &str,
) -> BTreeMap<(Option<String>, String), Pattern> {
    let mut patterns = BTreeMap::new();
    for entry in store.entries.iter().filter(|entry| entry.source == source) {
        let key = (
            normalize_level(entry.level.as_deref()),
            normalize_message(&entry.message),
        );
        let pattern = patterns.entry(key).or_insert_with(|| Pattern {
            message: entry.message.clone(),
            entries: Vec::new(),
        });
        pattern.entries.push(DiffEntry {
            id: entry.id,
            line_number: entry.line_number,
        });
    }
    patterns
}

fn normalize_level(level: Option<&str>) -> Option<String> {
    level.map(|level| level.trim().to_ascii_lowercase())
}

fn significant_change(left: usize, right: usize) -> bool {
    let difference = left.abs_diff(right);
    difference >= 2 && left.max(right) >= left.min(right).saturating_mul(2)
}

fn sort_diff_items(left: &DiffItem, right: &DiffItem) -> std::cmp::Ordering {
    right
        .left_count
        .max(right.right_count)
        .cmp(&left.left_count.max(left.right_count))
        .then_with(|| left.normalized_level.cmp(&right.normalized_level))
        .then_with(|| left.normalized_message.cmp(&right.normalized_message))
}

pub fn normalize_message(message: &str) -> String {
    let without_timestamps = remove_timestamps(message);
    let mut normalized = String::new();
    let mut previous_space = true;
    let mut previous_digit = false;

    for character in without_timestamps.chars().flat_map(char::to_lowercase) {
        if character.is_whitespace() {
            if !previous_space {
                normalized.push(' ');
            }
            previous_space = true;
            previous_digit = false;
        } else if character.is_ascii_digit() {
            if !previous_digit {
                normalized.push_str("<num>");
            }
            previous_space = false;
            previous_digit = true;
        } else {
            normalized.push(character);
            previous_space = false;
            previous_digit = false;
        }
    }

    normalized.trim().to_string()
}

fn remove_timestamps(message: &str) -> String {
    let bytes = message.as_bytes();
    let mut output = String::with_capacity(message.len());
    let mut index = 0;
    let mut copied_until = 0;

    while index + 10 <= bytes.len() {
        if is_timestamp_start(bytes, index)
            && (index == 0 || !bytes[index - 1].is_ascii_alphanumeric())
        {
            if let Some(end) = timestamp_end(bytes, index) {
                let start = if index > copied_until && bytes[index - 1] == b'[' {
                    index - 1
                } else {
                    index
                };
                let end = if bytes.get(end) == Some(&b']') {
                    end + 1
                } else {
                    end
                };
                output.push_str(&message[copied_until..start]);
                output.push(' ');
                copied_until = end;
                index = end;
                continue;
            }
        }
        index += 1;
    }
    output.push_str(&message[copied_until..]);
    output
}

fn is_timestamp_start(bytes: &[u8], index: usize) -> bool {
    bytes.get(index..index + 10).is_some_and(|part| {
        part[0..4].iter().all(u8::is_ascii_digit)
            && part[4] == b'-'
            && part[5..7].iter().all(u8::is_ascii_digit)
            && part[7] == b'-'
            && part[8..10].iter().all(u8::is_ascii_digit)
    })
}

fn timestamp_end(bytes: &[u8], start: usize) -> Option<usize> {
    let date_end = start + 10;
    let Some(separator) = bytes.get(date_end).copied() else {
        return Some(date_end);
    };
    if !matches!(separator, b'T' | b't' | b' ') {
        return Some(date_end);
    }

    let time_start = date_end + 1;
    if !digits(bytes, time_start, 2)
        || bytes.get(time_start + 2) != Some(&b':')
        || !digits(bytes, time_start + 3, 2)
        || bytes.get(time_start + 5) != Some(&b':')
        || !digits(bytes, time_start + 6, 2)
    {
        return Some(date_end);
    }
    let mut end = time_start + 8;
    if bytes.get(end) == Some(&b'.') {
        let fraction_start = end + 1;
        end = fraction_start;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            end += 1;
        }
        if end == fraction_start {
            return Some(date_end);
        }
    }
    if matches!(bytes.get(end), Some(b'Z' | b'z')) {
        end += 1;
    } else if matches!(bytes.get(end), Some(b'+' | b'-')) {
        if !digits(bytes, end + 1, 2)
            || bytes.get(end + 3) != Some(&b':')
            || !digits(bytes, end + 4, 2)
        {
            return Some(date_end);
        }
        end += 6;
    }
    Some(end)
}

fn digits(bytes: &[u8], start: usize, length: usize) -> bool {
    bytes
        .get(start..start + length)
        .is_some_and(|digits| digits.iter().all(u8::is_ascii_digit))
}

#[cfg(test)]
mod tests {
    use super::compare_sources;
    use crate::LogStore;

    #[test]
    fn groups_variable_timestamp_case_whitespace_and_numbers() {
        let mut store = LogStore::new();
        store.append_line(
            "before.log",
            4,
            "[2026-12-10T10:00:00Z] ERROR User 123 request 88 failed",
        );
        store.append_line(
            "before.log",
            9,
            "2026-12-10 10:01:03.5 ERROR   User 456 request 99 failed",
        );
        store.append_line(
            "after.log",
            2,
            "2026-12-11T11:00:00+00:00 error user 789 request 77 failed",
        );
        store.append_line(
            "after.log",
            8,
            "2026-12-11T11:01:00Z ERROR user 790 request 78 failed",
        );
        store.append_line(
            "after.log",
            12,
            "2026-12-11T11:02:00Z ERROR user 791 request 79 failed",
        );
        store.append_line(
            "after.log",
            13,
            "2026-12-11T11:03:00Z ERROR user 792 request 80 failed",
        );

        let summary = compare_sources(&store, "before.log", "after.log");
        assert_eq!(summary.changed.len(), 1);
        let changed = &summary.changed[0];
        assert_eq!(changed.left_count, 2);
        assert_eq!(changed.right_count, 4);
        assert_eq!(changed.left_entries[0].id, 0);
        assert_eq!(changed.left_entries[0].line_number, 4);
        assert_eq!(changed.right_entries[2].line_number, 12);
        assert!(changed.normalized_message.contains("<num>"));
        assert!(!changed.normalized_message.contains("2026"));
    }

    #[test]
    fn reports_added_removed_and_only_material_count_changes() {
        let mut store = LogStore::new();
        store.append_line("before.log", 1, "INFO cache 5 misses");
        store.append_line("before.log", 2, "INFO cache 8 misses");
        store.append_line("before.log", 3, "INFO quiet update 1");
        store.append_line("before.log", 4, "WARN old failure 1");
        store.append_line("before.log", 5, "WARN old failure 2");
        store.append_line("after.log", 5, "INFO cache 9 misses");
        store.append_line("after.log", 1, "INFO quiet update 2");
        store.append_line("after.log", 2, "ERROR new failure 31");
        store.append_line("after.log", 3, "ERROR new failure 32");
        store.append_line("after.log", 4, "ERROR new failure 33");

        let summary = compare_sources(&store, "before.log", "after.log");
        assert_eq!(summary.added.len(), 1);
        assert_eq!(summary.added[0].right_count, 3);
        assert_eq!(summary.removed.len(), 1);
        assert_eq!(summary.removed[0].left_count, 2);
        assert!(summary.changed.is_empty());
    }

    #[test]
    fn treats_a_level_change_as_distinct_patterns() {
        let mut store = LogStore::new();
        store.append_line(
            "before.log",
            1,
            r#"{"level":"INFO","message":"cache connection failed"}"#,
        );
        store.append_line(
            "after.log",
            1,
            r#"{"level":"ERROR","message":"cache connection failed"}"#,
        );

        let summary = compare_sources(&store, "before.log", "after.log");
        assert_eq!(summary.added.len(), 1);
        assert_eq!(summary.added[0].normalized_level.as_deref(), Some("error"));
        assert_eq!(summary.removed.len(), 1);
        assert_eq!(summary.removed[0].normalized_level.as_deref(), Some("info"));
        assert!(summary.changed.is_empty());
    }
}
