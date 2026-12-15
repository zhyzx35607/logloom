//! 两份日志的并排比较。
//!
//! [`crate::log_diff`] 保留了工作台原有的“消息模式统计”接口。这个模块提供
//! 面向文件和命令行的逐行结果，每一行都带有两侧的原始位置，网页可以据此
//! 回到对应上下文。

use crate::error_groups::{error_group_report, ErrorGroup, ErrorGroupFilter};
use crate::time_navigation::{at_or_before, parse_timestamp};
use crate::{LogEntry, LogStore};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;
use std::io;
use std::path::Path;

/// 一条比较结果的状态。
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ComparisonKind {
    /// 仅出现在右侧日志。
    Added,
    /// 仅出现在左侧日志。
    Removed,
    /// 两侧具有相同的级别和消息模式。
    Matching,
    /// 两侧在同一时间有记录，但消息模式发生变化。
    Changed,
}

impl ComparisonKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "removed",
            Self::Matching => "matching",
            Self::Changed => "changed",
        }
    }
}

impl fmt::Display for ComparisonKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// 比较结果中的日志行。保留完整 [`LogEntry`]，便于调用方显示原文和定位上下文。
#[derive(Clone, Debug, Serialize)]
pub struct ComparisonRow {
    pub kind: ComparisonKind,
    /// 用于内容配对的规范化键，格式为“级别 + 消除时间和数字后的消息”。
    pub normalized_key: String,
    /// 两侧首选的排序时间。没有时间戳时为 `None`。
    pub timestamp: Option<String>,
    pub left: Option<LogEntry>,
    pub right: Option<LogEntry>,
}

impl ComparisonRow {
    pub fn left_line(&self) -> Option<usize> {
        self.left.as_ref().map(|entry| entry.line_number)
    }

    pub fn right_line(&self) -> Option<usize> {
        self.right.as_ref().map(|entry| entry.line_number)
    }
}

/// 两份日志的逐行比较结果。
#[derive(Clone, Debug, Serialize)]
pub struct ComparisonResult {
    pub left_source: String,
    pub right_source: String,
    pub rows: Vec<ComparisonRow>,
    pub added: usize,
    pub removed: usize,
    pub matching: usize,
    pub changed: usize,
}

/// 兼容调用方常用的简短名称。
pub type CompareResult = ComparisonResult;
pub type CompareRow = ComparisonRow;
pub type CompareStatus = ComparisonKind;

/// 用于选择一个比较时段的一对时间戳边界，起止时间均包含在内。
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ComparisonWindow {
    /// 时段起点，必须是有效时间戳。
    pub from: String,
    /// 时段终点，必须是有效时间戳且不早于起点。
    pub to: String,
}

/// 错误指纹在两个时间窗口之间的出现次数变化。
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ErrorWindowChangeKind {
    /// 仅在右侧窗口出现。
    Added,
    /// 仅在左侧窗口出现。
    Removed,
    /// 右侧窗口的出现次数更多。
    Increased,
    /// 右侧窗口的出现次数更少。
    Decreased,
    /// 两侧窗口的出现次数相同。
    Unchanged,
}

/// 按窗口间变化类型汇总的错误指纹数量。
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ErrorWindowChangeCounts {
    /// 仅在右侧出现的指纹数量。
    pub added: usize,
    /// 仅在左侧出现的指纹数量。
    pub removed: usize,
    /// 出现次数增加的指纹数量。
    pub increased: usize,
    /// 出现次数减少的指纹数量。
    pub decreased: usize,
    /// 出现次数不变的指纹数量。
    pub unchanged: usize,
}

/// 一个错误指纹，以及它在两个时段中的计数和原始日志位置。
#[derive(Clone, Debug, Serialize)]
pub struct ErrorWindowComparisonRow {
    /// 两个窗口之间的变化类型。
    pub kind: ErrorWindowChangeKind,
    /// 错误级别。
    pub level: String,
    /// 与 [`crate::error_groups::error_group_report`] 相同规则生成的规范化键。
    pub normalized_key: String,
    /// 左侧窗口中的出现次数。
    pub left_count: usize,
    /// 右侧窗口中的出现次数。
    pub right_count: usize,
    /// 左侧窗口中的错误组，保留组内原始日志行。
    pub left: Option<ErrorGroup>,
    /// 右侧窗口中的错误组，保留组内原始日志行。
    pub right: Option<ErrorGroup>,
}

/// 两个闭区间时间窗口之间的错误指纹比较结果。
#[derive(Clone, Debug, Serialize)]
pub struct ErrorWindowComparison {
    /// 应用的日志来源筛选；未筛选时为 `None`。
    pub source: Option<String>,
    /// 左侧时间窗口。
    pub left_window: ComparisonWindow,
    /// 右侧时间窗口。
    pub right_window: ComparisonWindow,
    /// 左侧窗口内参与比较的错误日志总数。
    pub left_total_errors: usize,
    /// 右侧窗口内参与比较的错误日志总数。
    pub right_total_errors: usize,
    /// 按变化类型汇总的指纹数量。
    pub counts: ErrorWindowChangeCounts,
    /// 按级别和规范化键排序的指纹比较行。
    pub rows: Vec<ErrorWindowComparisonRow>,
}

/// 比较已解析日志条目在两个闭区间时间窗口内的错误指纹。
///
/// 仅处理时间戳有效且落在各自窗口内的 `ERROR`、`FATAL` 和 `CRITICAL` 条目。
/// 错误指纹使用 [`crate::error_groups::error_group_report`] 的规范化规则，
/// 每一侧的错误组会保留原始日志来源、行号和条目。窗口边界必须有效，且起点
/// 不得晚于终点，否则返回 [`io::ErrorKind::InvalidInput`]。
pub fn compare_error_windows(
    entries: &[LogEntry],
    source: Option<&str>,
    left_window: &ComparisonWindow,
    right_window: &ComparisonWindow,
) -> io::Result<ErrorWindowComparison> {
    validate_window("左侧", left_window)?;
    validate_window("右侧", right_window)?;

    let source = source.filter(|source| !source.trim().is_empty());
    let left_report = error_group_report(
        entries,
        &ErrorGroupFilter {
            source: source.map(str::to_string),
            from: Some(left_window.from.clone()),
            to: Some(left_window.to.clone()),
            ..ErrorGroupFilter::default()
        },
    );
    let right_report = error_group_report(
        entries,
        &ErrorGroupFilter {
            source: source.map(str::to_string),
            from: Some(right_window.from.clone()),
            to: Some(right_window.to.clone()),
            ..ErrorGroupFilter::default()
        },
    );

    let left_total_errors = left_report.total_entries;
    let right_total_errors = right_report.total_entries;
    let mut left_groups = left_report
        .groups
        .into_iter()
        .map(|group| {
            (
                (
                    group.level.clone(),
                    group.normalized_type.clone(),
                    group.normalized_body.clone(),
                ),
                group,
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut right_groups = right_report
        .groups
        .into_iter()
        .map(|group| {
            (
                (
                    group.level.clone(),
                    group.normalized_type.clone(),
                    group.normalized_body.clone(),
                ),
                group,
            )
        })
        .collect::<BTreeMap<_, _>>();
    let keys = left_groups
        .keys()
        .chain(right_groups.keys())
        .cloned()
        .collect::<BTreeSet<_>>();

    let mut counts = ErrorWindowChangeCounts::default();
    let mut rows = Vec::with_capacity(keys.len());
    for (level, normalized_type, normalized_body) in keys {
        let group_key = (level.clone(), normalized_type, normalized_body);
        let left = left_groups.remove(&group_key);
        let right = right_groups.remove(&group_key);
        let normalized_message = left
            .as_ref()
            .or(right.as_ref())
            .map(|group| group.normalized_message.clone())
            .expect("comparison keys originate from a group");
        let left_count = left.as_ref().map_or(0, |group| group.count);
        let right_count = right.as_ref().map_or(0, |group| group.count);
        let kind = match (left_count, right_count) {
            (0, _) => ErrorWindowChangeKind::Added,
            (_, 0) => ErrorWindowChangeKind::Removed,
            (left, right) if right > left => ErrorWindowChangeKind::Increased,
            (left, right) if right < left => ErrorWindowChangeKind::Decreased,
            _ => ErrorWindowChangeKind::Unchanged,
        };
        match kind {
            ErrorWindowChangeKind::Added => counts.added += 1,
            ErrorWindowChangeKind::Removed => counts.removed += 1,
            ErrorWindowChangeKind::Increased => counts.increased += 1,
            ErrorWindowChangeKind::Decreased => counts.decreased += 1,
            ErrorWindowChangeKind::Unchanged => counts.unchanged += 1,
        }
        rows.push(ErrorWindowComparisonRow {
            kind,
            level,
            normalized_key: normalized_message,
            left_count,
            right_count,
            left,
            right,
        });
    }

    Ok(ErrorWindowComparison {
        source: source.map(str::to_string),
        left_window: left_window.clone(),
        right_window: right_window.clone(),
        left_total_errors,
        right_total_errors,
        counts,
        rows,
    })
}

fn validate_window(side: &str, window: &ComparisonWindow) -> io::Result<()> {
    if parse_timestamp(&window.from).is_none()
        || parse_timestamp(&window.to).is_none()
        || !at_or_before(&window.from, &window.to)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{side}时间窗口需要有效且按先后排列的起止时间"),
        ));
    }
    Ok(())
}

/// 从两个文件读取日志并进行比较。
pub fn compare_files(
    left: impl AsRef<Path>,
    right: impl AsRef<Path>,
) -> io::Result<ComparisonResult> {
    compare_files_with_normalization(left, right, true)
}

/// 从两个文件读取日志并进行比较，可选择是否对内容进行规范化。
pub fn compare_files_with_normalization(
    left: impl AsRef<Path>,
    right: impl AsRef<Path>,
    normalize: bool,
) -> io::Result<ComparisonResult> {
    let left = left.as_ref();
    let right = right.as_ref();
    if left.canonicalize()? == right.canonicalize()? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "两份日志不能是同一个文件",
        ));
    }
    let mut store = LogStore::new();
    store.load_path(left)?;
    store.load_path(right)?;
    Ok(compare_sources_with_normalization(
        &store,
        &left.display().to_string(),
        &right.display().to_string(),
        normalize,
    ))
}

/// 比较一个 [`LogStore`] 中的两个来源。
pub fn compare_sources(
    store: &LogStore,
    left_source: &str,
    right_source: &str,
) -> ComparisonResult {
    compare_sources_with_normalization(store, left_source, right_source, true)
}

/// 比较一个 [`LogStore`] 中的两个来源，可选择是否对内容进行规范化。
pub fn compare_sources_with_normalization(
    store: &LogStore,
    left_source: &str,
    right_source: &str,
    normalize: bool,
) -> ComparisonResult {
    let left = store
        .entries
        .iter()
        .filter(|entry| entry.source == left_source)
        .cloned()
        .collect::<Vec<_>>();
    let right = store
        .entries
        .iter()
        .filter(|entry| entry.source == right_source)
        .cloned()
        .collect::<Vec<_>>();
    compare_entries_with_normalization(left_source, right_source, &left, &right, normalize)
}

/// 比较两组已解析日志。该函数适合网页导入等已经拥有 [`LogEntry`] 的调用方。
pub fn compare_entries(
    left_source: &str,
    right_source: &str,
    left: &[LogEntry],
    right: &[LogEntry],
) -> ComparisonResult {
    compare_entries_with_normalization(left_source, right_source, left, right, true)
}

/// 比较两组已解析日志，可选择是否对内容进行规范化。
pub fn compare_entries_with_normalization(
    left_source: &str,
    right_source: &str,
    left: &[LogEntry],
    right: &[LogEntry],
    normalize: bool,
) -> ComparisonResult {
    let mut left_by_key = group_entries(left, normalize);
    let mut right_by_key = group_entries(right, normalize);
    let mut rows = Vec::new();

    // 同一时间点先按内容配对，避免重复时间戳下不同顺序的相同行被误判为变化。
    // 去掉相同内容后，再按原始顺序配对剩余行作为变化。
    let mut left_by_timestamp = timestamp_indexes(left);
    let mut right_by_timestamp = timestamp_indexes(right);
    let shared_timestamps = left_by_timestamp
        .keys()
        .filter(|timestamp| right_by_timestamp.contains_key(*timestamp))
        .cloned()
        .collect::<Vec<_>>();
    for timestamp in shared_timestamps {
        let left_indexes = left_by_timestamp.remove(&timestamp).unwrap_or_default();
        let right_indexes = right_by_timestamp.remove(&timestamp).unwrap_or_default();

        let mut right_by_content: HashMap<String, VecDeque<usize>> = HashMap::new();
        for &right_index in &right_indexes {
            right_by_content
                .entry(comparison_content_key(&right[right_index], normalize))
                .or_default()
                .push_back(right_index);
        }
        let mut matched_left = HashSet::new();
        let mut matched_right = HashSet::new();
        for &left_index in &left_indexes {
            let left_entry = &left[left_index];
            let key = comparison_content_key(left_entry, normalize);
            let Some(right_index) = right_by_content.get_mut(&key).and_then(VecDeque::pop_front)
            else {
                continue;
            };
            let right_entry = &right[right_index];
            matched_left.insert(left_index);
            matched_right.insert(right_index);
            remove_group_entry(&mut left_by_key, left_entry, normalize);
            remove_group_entry(&mut right_by_key, right_entry, normalize);
            rows.push(ComparisonRow {
                kind: ComparisonKind::Matching,
                normalized_key: key,
                timestamp: row_timestamp(Some(left_entry), Some(right_entry)),
                left: Some(left_entry.clone()),
                right: Some(right_entry.clone()),
            });
        }

        let unmatched_left = left_indexes
            .into_iter()
            .filter(|index| !matched_left.contains(index))
            .collect::<Vec<_>>();
        let unmatched_right = right_indexes
            .into_iter()
            .filter(|index| !matched_right.contains(index))
            .collect::<Vec<_>>();
        for (left_index, right_index) in unmatched_left.iter().zip(unmatched_right.iter()) {
            let left_entry = &left[*left_index];
            let right_entry = &right[*right_index];
            remove_group_entry(&mut left_by_key, left_entry, normalize);
            remove_group_entry(&mut right_by_key, right_entry, normalize);
            rows.push(ComparisonRow {
                kind: ComparisonKind::Changed,
                normalized_key: format!(
                    "{} => {}",
                    comparison_content_key(left_entry, normalize),
                    comparison_content_key(right_entry, normalize)
                ),
                timestamp: row_timestamp(Some(left_entry), Some(right_entry)),
                left: Some(left_entry.clone()),
                right: Some(right_entry.clone()),
            });
        }
    }

    // 配对相同内容模式的记录。出现次数不一致时，未配对部分保留为新增或消失，
    // 因而每一条输出行都能直接回到原始文件中的行号。
    let keys = left_by_key
        .keys()
        .chain(right_by_key.keys())
        .cloned()
        .collect::<HashSet<_>>();
    for key in keys {
        let mut left_entries = left_by_key.remove(&key).unwrap_or_default();
        let mut right_entries = right_by_key.remove(&key).unwrap_or_default();
        let pairs = left_entries.len().min(right_entries.len());
        for _ in 0..pairs {
            let left_entry = left_entries.remove(0);
            let right_entry = right_entries.remove(0);
            rows.push(ComparisonRow {
                kind: ComparisonKind::Matching,
                normalized_key: key.clone(),
                timestamp: row_timestamp(Some(&left_entry), Some(&right_entry)),
                left: Some(left_entry),
                right: Some(right_entry),
            });
        }
        for entry in left_entries {
            rows.push(ComparisonRow {
                kind: ComparisonKind::Removed,
                normalized_key: key.clone(),
                timestamp: entry.timestamp.clone(),
                left: Some(entry),
                right: None,
            });
        }
        for entry in right_entries {
            rows.push(ComparisonRow {
                kind: ComparisonKind::Added,
                normalized_key: key.clone(),
                timestamp: entry.timestamp.clone(),
                left: None,
                right: Some(entry),
            });
        }
    }

    rows.sort_by(|left, right| {
        compare_timestamps(
            row_timestamp(left.left.as_ref(), left.right.as_ref()).as_deref(),
            row_timestamp(right.left.as_ref(), right.right.as_ref()).as_deref(),
        )
        .then_with(|| left.left_line().cmp(&right.left_line()))
        .then_with(|| left.right_line().cmp(&right.right_line()))
        .then_with(|| left.normalized_key.cmp(&right.normalized_key))
    });

    let mut result = ComparisonResult {
        left_source: left_source.to_string(),
        right_source: right_source.to_string(),
        rows,
        added: 0,
        removed: 0,
        matching: 0,
        changed: 0,
    };
    for row in &result.rows {
        match row.kind {
            ComparisonKind::Added => result.added += 1,
            ComparisonKind::Removed => result.removed += 1,
            ComparisonKind::Matching => result.matching += 1,
            ComparisonKind::Changed => result.changed += 1,
        }
    }
    result
}

/// 返回一条日志的规范化内容键。
pub fn content_key(entry: &LogEntry) -> String {
    comparison_content_key(entry, true)
}

fn comparison_content_key(entry: &LogEntry, normalize: bool) -> String {
    let (level, message) = if normalize {
        (
            entry
                .level
                .as_deref()
                .map(|level| level.trim().to_ascii_lowercase())
                .unwrap_or_default(),
            normalize_message(&entry.message),
        )
    } else {
        (
            entry.level.as_deref().unwrap_or_default().to_string(),
            entry.message.clone(),
        )
    };
    format!("{level}\u{1f}|{message}")
}

fn group_entries(entries: &[LogEntry], normalize: bool) -> BTreeMap<String, Vec<LogEntry>> {
    let mut groups = BTreeMap::new();
    for entry in entries {
        groups
            .entry(comparison_content_key(entry, normalize))
            .or_insert_with(Vec::new)
            .push(entry.clone());
    }
    groups
}

fn timestamp_indexes(entries: &[LogEntry]) -> HashMap<i64, Vec<usize>> {
    let mut indexes = HashMap::new();
    for (index, entry) in entries.iter().enumerate() {
        if let Some(timestamp) = entry
            .timestamp
            .as_deref()
            .and_then(crate::time_navigation::parse_timestamp)
        {
            let timestamp = (timestamp * 1_000_000.0).round() as i64;
            indexes
                .entry(timestamp)
                .or_insert_with(Vec::new)
                .push(index);
        }
    }
    indexes
}

fn remove_group_entry(
    groups: &mut BTreeMap<String, Vec<LogEntry>>,
    entry: &LogEntry,
    normalize: bool,
) {
    let key = comparison_content_key(entry, normalize);
    let Some(entries) = groups.get_mut(&key) else {
        return;
    };
    if let Some(index) = entries
        .iter()
        .position(|candidate| candidate.id == entry.id)
    {
        entries.remove(index);
    }
    if entries.is_empty() {
        groups.remove(&key);
    }
}

fn row_timestamp(left: Option<&LogEntry>, right: Option<&LogEntry>) -> Option<String> {
    left.and_then(|entry| entry.timestamp.clone())
        .or_else(|| right.and_then(|entry| entry.timestamp.clone()))
}

fn compare_timestamps(left: Option<&str>, right: Option<&str>) -> std::cmp::Ordering {
    match (
        left.and_then(crate::time_navigation::parse_timestamp),
        right.and_then(crate::time_navigation::parse_timestamp),
    ) {
        (Some(left), Some(right)) => left
            .partial_cmp(&right)
            .unwrap_or(std::cmp::Ordering::Equal),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

fn normalize_message(message: &str) -> String {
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
    use super::{
        compare_error_windows, compare_files, compare_sources, compare_sources_with_normalization,
        ComparisonKind, ComparisonWindow, ErrorWindowChangeKind,
    };
    use crate::LogStore;

    fn append_error(
        store: &mut LogStore,
        source: &str,
        line_number: usize,
        timestamp: Option<&str>,
        level: &str,
        message: &str,
    ) {
        let timestamp_field = timestamp
            .map(|timestamp| format!(r#","timestamp":"{timestamp}""#))
            .unwrap_or_default();
        let raw = format!(r#"{{"level":"{level}"{timestamp_field},"message":"{message}"}}"#);
        store.append_line(source, line_number, raw);
    }

    fn row_with_message<'a>(
        result: &'a super::ErrorWindowComparison,
        message: &str,
    ) -> &'a super::ErrorWindowComparisonRow {
        result
            .rows
            .iter()
            .find(|row| {
                row.left
                    .as_ref()
                    .or(row.right.as_ref())
                    .is_some_and(|group| group.message.contains(message))
            })
            .expect("comparison row should exist")
    }

    #[test]
    fn compares_error_fingerprints_inclusive_windows_and_preserves_locations() {
        let mut store = LogStore::new();
        append_error(
            &mut store,
            "app.log",
            10,
            Some("2026-12-15T00:00:00Z"),
            "ERROR",
            "decreased fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            11,
            Some("2026-12-15T00:02:00Z"),
            "ERROR",
            "removed fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            12,
            Some("2026-12-15T00:01:00Z"),
            "ERROR",
            "increased fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            13,
            Some("2026-12-15T00:01:30Z"),
            "ERROR",
            "decreased fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            14,
            Some("2026-12-15T00:01:00Z"),
            "ERROR",
            "unchanged fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            16,
            None,
            "ERROR",
            "ignored fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            17,
            Some("not-a-timestamp"),
            "ERROR",
            "ignored fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            18,
            Some("2026-12-14T23:59:59Z"),
            "ERROR",
            "outside fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            19,
            Some("2026-12-15T00:01:00Z"),
            "INFO",
            "ignored info",
        );

        append_error(
            &mut store,
            "app.log",
            30,
            Some("2026-12-16T00:00:00Z"),
            "ERROR",
            "added fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            31,
            Some("2026-12-16T00:01:00Z"),
            "ERROR",
            "increased fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            32,
            Some("2026-12-16T00:01:30Z"),
            "ERROR",
            "increased fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            33,
            Some("2026-12-16T00:01:00Z"),
            "ERROR",
            "decreased fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            34,
            Some("2026-12-16T00:02:00Z"),
            "ERROR",
            "unchanged fingerprint",
        );
        append_error(
            &mut store,
            "other.log",
            40,
            Some("2026-12-16T00:01:00Z"),
            "ERROR",
            "increased fingerprint",
        );
        append_error(
            &mut store,
            "app.log",
            41,
            Some("2026-12-17T00:00:00Z"),
            "ERROR",
            "outside fingerprint",
        );

        let left_window = ComparisonWindow {
            from: "2026-12-15T00:00:00Z".to_string(),
            to: "2026-12-15T00:02:00Z".to_string(),
        };
        let right_window = ComparisonWindow {
            from: "2026-12-16T00:00:00Z".to_string(),
            to: "2026-12-16T00:02:00Z".to_string(),
        };
        let result =
            compare_error_windows(&store.entries, Some("app.log"), &left_window, &right_window)
                .unwrap();

        assert_eq!(result.source.as_deref(), Some("app.log"));
        assert_eq!(result.left_total_errors, 5);
        assert_eq!(result.right_total_errors, 5);
        assert_eq!(result.counts.added, 1);
        assert_eq!(result.counts.removed, 1);
        assert_eq!(result.counts.increased, 1);
        assert_eq!(result.counts.decreased, 1);
        assert_eq!(result.counts.unchanged, 1);

        let added = row_with_message(&result, "added fingerprint");
        assert_eq!(added.kind, ErrorWindowChangeKind::Added);
        assert!(added.left.is_none());
        assert_eq!(added.right.as_ref().unwrap().first_line_number, 30);

        let removed = row_with_message(&result, "removed fingerprint");
        assert_eq!(removed.kind, ErrorWindowChangeKind::Removed);
        assert_eq!(removed.left.as_ref().unwrap().last_line_number, 11);
        assert!(removed.right.is_none());

        let increased = row_with_message(&result, "increased fingerprint");
        assert_eq!(increased.kind, ErrorWindowChangeKind::Increased);
        assert_eq!(increased.left_count, 1);
        assert_eq!(increased.right_count, 2);
        assert_eq!(increased.left.as_ref().unwrap().first_source, "app.log");
        assert_eq!(increased.left.as_ref().unwrap().first_line_number, 12);
        assert_eq!(increased.right.as_ref().unwrap().first_line_number, 31);
        assert_eq!(increased.right.as_ref().unwrap().entries[1].line_number, 32);

        let decreased = row_with_message(&result, "decreased fingerprint");
        assert_eq!(decreased.kind, ErrorWindowChangeKind::Decreased);
        assert_eq!(decreased.left_count, 2);
        assert_eq!(decreased.right_count, 1);
        assert_eq!(decreased.left.as_ref().unwrap().first_line_number, 10);
        assert_eq!(decreased.right.as_ref().unwrap().first_line_number, 33);

        let unchanged = row_with_message(&result, "unchanged fingerprint");
        assert_eq!(unchanged.kind, ErrorWindowChangeKind::Unchanged);
        assert_eq!(unchanged.right.as_ref().unwrap().last_line_number, 34);
    }

    #[test]
    fn error_window_comparison_keeps_distinct_fingerprints_with_delimiter_collisions() {
        let mut store = LogStore::new();
        let left_window = ComparisonWindow {
            from: "2026-12-15T00:00:00Z".to_string(),
            to: "2026-12-15T00:00:00Z".to_string(),
        };
        let right_window = ComparisonWindow {
            from: "2026-12-16T00:00:00Z".to_string(),
            to: "2026-12-16T00:00:00Z".to_string(),
        };
        for (source, line, timestamp) in [
            ("app.log", 1, "2026-12-15T00:00:00Z"),
            ("app.log", 2, "2026-12-15T00:00:00Z"),
            ("app.log", 3, "2026-12-16T00:00:00Z"),
            ("app.log", 4, "2026-12-16T00:00:00Z"),
        ] {
            let message = if line % 2 == 0 {
                "Thing: SubError: detail"
            } else {
                "detail"
            };
            let raw = if line % 2 == 0 {
                format!(r#"{{"timestamp":"{timestamp}","level":"ERROR","message":"{message}"}}"#)
            } else {
                format!(
                    r#"{{"timestamp":"{timestamp}","level":"ERROR","error_type":"Thing: SubError","message":"{message}"}}"#
                )
            };
            store.append_line(source, line, raw);
        }

        let result =
            compare_error_windows(&store.entries, Some("app.log"), &left_window, &right_window)
                .unwrap();
        assert_eq!(result.rows.len(), 2);
        assert!(result.rows.iter().all(|row| {
            row.kind == ErrorWindowChangeKind::Unchanged
                && row.normalized_key == "thing: suberror: detail"
        }));
        let error_types = result
            .rows
            .iter()
            .map(|row| row.left.as_ref().unwrap().error_type.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(error_types, ["", "Thing: SubError"].into_iter().collect());
    }

    #[test]
    fn error_window_comparison_rejects_invalid_and_reversed_windows() {
        let store = LogStore::new();
        let valid = ComparisonWindow {
            from: "2026-12-15T00:00:00Z".to_string(),
            to: "2026-12-16T00:00:00Z".to_string(),
        };
        let invalid = ComparisonWindow {
            from: "invalid".to_string(),
            to: "2026-12-16T00:00:00Z".to_string(),
        };
        let reversed = ComparisonWindow {
            from: "2026-12-16T00:00:00Z".to_string(),
            to: "2026-12-15T00:00:00Z".to_string(),
        };

        let error = compare_error_windows(&store.entries, None, &invalid, &valid).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        let error = compare_error_windows(&store.entries, None, &valid, &reversed).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn reports_all_row_kinds_and_locations() {
        let mut store = LogStore::new();
        store.append_line("before.log", 1, "2026-12-10T10:00:00Z INFO same 1");
        store.append_line("before.log", 2, "2026-12-10T10:01:00Z INFO old 2");
        store.append_line("before.log", 3, "2026-12-10T10:02:00Z INFO changed 3");
        store.append_line("after.log", 1, "2026-12-10T10:00:00Z INFO same 9");
        store.append_line("after.log", 2, "2026-12-10T10:03:00Z INFO new 4");
        store.append_line("after.log", 3, "2026-12-10T10:02:00Z ERROR changed 3");

        let result = compare_sources(&store, "before.log", "after.log");
        assert_eq!(result.matching, 1);
        assert_eq!(result.removed, 1);
        assert_eq!(result.added, 1);
        assert_eq!(result.changed, 1);
        assert!(result.rows.iter().any(|row| {
            row.kind == ComparisonKind::Changed
                && row.left_line() == Some(3)
                && row.right_line() == Some(3)
        }));
    }

    #[test]
    fn normalizes_timestamps_numbers_and_case() {
        let mut store = LogStore::new();
        store.append_line("left", 4, "[2026-12-10T10:00:00Z] ERROR User 123 failed");
        store.append_line("right", 8, "2026-12-11T11:00:00Z error user 456 failed");
        let result = compare_sources(&store, "left", "right");
        assert_eq!(result.matching, 1);
        assert_eq!(result.added, 0);
        assert_eq!(result.removed, 0);
    }

    #[test]
    fn disabling_normalization_preserves_timestamp_number_and_case_differences() {
        let mut store = LogStore::new();
        store.append_line("left", 1, "2026-12-10T10:00:00Z ERROR User 123 failed");
        store.append_line("right", 1, "2026-12-11T11:00:00Z error user 456 failed");

        let result = compare_sources_with_normalization(&store, "left", "right", false);
        assert_eq!(result.matching, 0);
        assert_eq!(result.added, 1);
        assert_eq!(result.removed, 1);
    }

    #[test]
    fn rejects_the_same_file_even_when_paths_use_different_spelling() {
        let left = std::path::Path::new(file!());
        let right = left.parent().unwrap().join("./mod.rs");
        let error = compare_files(left, right).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(error.to_string().contains("同一个文件"));
    }

    #[test]
    fn occurrence_count_differences_are_added_or_removed_rows() {
        let mut store = LogStore::new();
        store.append_line("before", 1, "ERROR connection refused");
        store.append_line("before", 2, "ERROR connection refused");
        store.append_line("after", 1, "ERROR connection refused");

        let result = compare_sources(&store, "before", "after");
        assert_eq!(result.matching, 1);
        assert_eq!(result.removed, 1);
        assert_eq!(result.added, 0);
        assert_eq!(result.changed, 0);
    }

    #[test]
    fn matches_same_timestamp_content_before_pairing_changes() {
        let mut store = LogStore::new();
        store.append_line("before.log", 1, "2026-12-10T10:00:00Z INFO old message");
        store.append_line(
            "before.log",
            2,
            "2026-12-10T10:00:00Z INFO unchanged message",
        );
        store.append_line(
            "after.log",
            1,
            "2026-12-10T10:00:00Z INFO unchanged message",
        );
        store.append_line("after.log", 2, "2026-12-10T10:00:00Z INFO new message");

        let result = compare_sources(&store, "before.log", "after.log");
        let matching = result
            .rows
            .iter()
            .find(|row| row.kind == ComparisonKind::Matching)
            .unwrap();
        let changed = result
            .rows
            .iter()
            .find(|row| row.kind == ComparisonKind::Changed)
            .unwrap();

        assert_eq!(result.matching, 1);
        assert_eq!(result.changed, 1);
        assert_eq!(matching.left_line(), Some(2));
        assert_eq!(matching.right_line(), Some(1));
        assert_eq!(changed.left_line(), Some(1));
        assert_eq!(changed.right_line(), Some(2));
    }
}
