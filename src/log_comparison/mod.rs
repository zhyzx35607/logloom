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

/// 有效时间戳范围，值保留日志中的原始表示。
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ErrorLogTimestampRange {
    pub earliest: Option<String>,
    pub latest: Option<String>,
}

/// 单侧日志的记录计数和时间范围。
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct ErrorLogComparisonSide {
    pub source: String,
    pub record_count: usize,
    pub error_record_count: usize,
    pub unrecognized_records: usize,
    pub timestamp_range: ErrorLogTimestampRange,
}

/// 两份错误日志对比中的变化类型。
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ErrorLogChangeKind {
    Added,
    Removed,
    Increased,
    Decreased,
    Unchanged,
}

/// 按变化类型汇总的错误指纹数量。
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct ErrorLogChangeCounts {
    pub added: usize,
    pub removed: usize,
    pub increased: usize,
    pub decreased: usize,
    pub unchanged: usize,
}

/// 一个错误指纹在对比两侧的计数和分组详情。
#[derive(Clone, Debug, Serialize)]
pub struct ErrorLogComparisonRow {
    pub kind: ErrorLogChangeKind,
    pub level: String,
    pub normalized_key: String,
    pub before_count: usize,
    pub after_count: usize,
    pub delta: isize,
    pub before: Option<ErrorGroup>,
    pub after: Option<ErrorGroup>,
}

/// 两份错误日志的指纹变化和各自汇总信息。
#[derive(Clone, Debug, Serialize)]
pub struct ErrorLogComparison {
    pub before: ErrorLogComparisonSide,
    pub after: ErrorLogComparisonSide,
    pub counts: ErrorLogChangeCounts,
    pub rows: Vec<ErrorLogComparisonRow>,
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

/// Compare error fingerprints across two independently parsed log sources.
///
/// Error groups use the default [`ErrorGroupFilter`] and preserve their source
/// entries, including source names and line numbers. Timestamp ranges include
/// valid timestamps from every record, not only error records.
pub fn compare_error_logs(
    before_source: &str,
    before_entries: &[LogEntry],
    after_source: &str,
    after_entries: &[LogEntry],
) -> ErrorLogComparison {
    let before_report = error_group_report(before_entries, &ErrorGroupFilter::default());
    let after_report = error_group_report(after_entries, &ErrorGroupFilter::default());
    let before =
        error_log_comparison_side(before_source, before_entries, before_report.total_entries);
    let after = error_log_comparison_side(after_source, after_entries, after_report.total_entries);

    let mut before_groups = before_report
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
    let mut after_groups = after_report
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
    let fingerprints = before_groups
        .keys()
        .chain(after_groups.keys())
        .cloned()
        .collect::<BTreeSet<_>>();

    let mut counts = ErrorLogChangeCounts::default();
    let mut rows = Vec::with_capacity(fingerprints.len());
    for fingerprint in fingerprints {
        let before_group = before_groups.remove(&fingerprint);
        let after_group = after_groups.remove(&fingerprint);
        let before_count = before_group.as_ref().map_or(0, |group| group.count);
        let after_count = after_group.as_ref().map_or(0, |group| group.count);
        let kind = match before_count.cmp(&after_count) {
            std::cmp::Ordering::Equal => ErrorLogChangeKind::Unchanged,
            std::cmp::Ordering::Less if before_count == 0 => ErrorLogChangeKind::Added,
            std::cmp::Ordering::Greater if after_count == 0 => ErrorLogChangeKind::Removed,
            std::cmp::Ordering::Less => ErrorLogChangeKind::Increased,
            std::cmp::Ordering::Greater => ErrorLogChangeKind::Decreased,
        };
        match kind {
            ErrorLogChangeKind::Added => counts.added += 1,
            ErrorLogChangeKind::Removed => counts.removed += 1,
            ErrorLogChangeKind::Increased => counts.increased += 1,
            ErrorLogChangeKind::Decreased => counts.decreased += 1,
            ErrorLogChangeKind::Unchanged => counts.unchanged += 1,
        }
        let normalized_key = before_group
            .as_ref()
            .or(after_group.as_ref())
            .map(|group| group.normalized_message.clone())
            .expect("comparison fingerprints originate from a group");

        rows.push((
            fingerprint,
            ErrorLogComparisonRow {
                kind,
                level: before_group
                    .as_ref()
                    .or(after_group.as_ref())
                    .expect("comparison fingerprints originate from a group")
                    .level
                    .clone(),
                normalized_key,
                before_count,
                after_count,
                delta: signed_count_delta(before_count, after_count),
                before: before_group,
                after: after_group,
            },
        ));
    }
    rows.sort_by(|(left_fingerprint, left), (right_fingerprint, right)| {
        right
            .delta
            .unsigned_abs()
            .cmp(&left.delta.unsigned_abs())
            .then_with(|| left_fingerprint.cmp(right_fingerprint))
    });

    ErrorLogComparison {
        before,
        after,
        counts,
        rows: rows.into_iter().map(|(_, row)| row).collect(),
    }
}

fn error_log_comparison_side(
    source: &str,
    entries: &[LogEntry],
    error_record_count: usize,
) -> ErrorLogComparisonSide {
    let unrecognized_records = entries
        .iter()
        .filter(|entry| {
            entry.level.as_deref().is_none_or(|level| {
                !matches!(
                    level.trim().to_ascii_uppercase().as_str(),
                    "TRACE"
                        | "DEBUG"
                        | "INFO"
                        | "WARN"
                        | "WARNING"
                        | "ERROR"
                        | "FATAL"
                        | "CRITICAL"
                )
            })
        })
        .count();
    let timestamps = entries.iter().filter_map(|entry| {
        entry
            .timestamp
            .as_deref()
            .and_then(parse_timestamp)
            .map(|timestamp| (timestamp, entry.timestamp.as_deref().unwrap_or_default()))
    });
    let timestamp_range = ErrorLogTimestampRange {
        earliest: timestamps
            .clone()
            .min_by(|(left, _), (right, _)| left.total_cmp(right))
            .map(|(_, value)| value.to_string()),
        latest: timestamps
            .max_by(|(left, _), (right, _)| left.total_cmp(right))
            .map(|(_, value)| value.to_string()),
    };

    ErrorLogComparisonSide {
        source: source.to_string(),
        record_count: entries.len(),
        error_record_count,
        unrecognized_records,
        timestamp_range,
    }
}

fn signed_count_delta(before: usize, after: usize) -> isize {
    match after.cmp(&before) {
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => isize::try_from(after - before).unwrap_or(isize::MAX),
        std::cmp::Ordering::Less => isize::try_from(before - after)
            .map(|difference| -difference)
            .unwrap_or(isize::MIN),
    }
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
        compare_error_logs, compare_error_windows, compare_files, compare_sources,
        compare_sources_with_normalization, ComparisonKind, ComparisonWindow, ErrorLogChangeKind,
        ErrorWindowChangeKind,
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

    fn error_log_row_with_message<'a>(
        result: &'a super::ErrorLogComparison,
        message: &str,
    ) -> &'a super::ErrorLogComparisonRow {
        result
            .rows
            .iter()
            .find(|row| {
                row.before
                    .as_ref()
                    .or(row.after.as_ref())
                    .is_some_and(|group| group.message.contains(message))
            })
            .expect("comparison row should exist")
    }

    #[test]
    fn compares_error_log_fingerprints_counts_and_timestamp_ranges() {
        let mut before = LogStore::new();
        let mut after = LogStore::new();
        let mut line = 1;
        for message in [
            "increased request 100 failed",
            "increased request 200 failed",
            "decreased request 10 timeout",
            "decreased request 11 timeout",
            "decreased request 12 timeout",
            "decreased request 13 timeout",
            "removed request 20 gone",
            "removed request 21 gone",
            "removed request 22 gone",
            "unchanged request 30 stable",
        ] {
            append_error(
                &mut before,
                "before-input",
                line,
                Some(&format!("2026-12-18T00:{:02}:00Z", line)),
                "ERROR",
                message,
            );
            line += 1;
        }
        before.append_line(
            "before-input",
            line,
            r#"{"timestamp":"2026-12-17T23:59:00Z","level":"INFO","message":"ordinary"}"#,
        );
        line += 1;
        before.append_line("before-input", line, "unrecognized input");

        for (line, message) in [
            (1, "increased request 300 failed"),
            (2, "increased request 400 failed"),
            (3, "increased request 500 failed"),
            (4, "increased request 600 failed"),
            (5, "decreased request 14 timeout"),
            (6, "decreased request 15 timeout"),
            (7, "added request 40 created"),
            (8, "added request 41 created"),
            (9, "unchanged request 31 stable"),
        ] {
            append_error(
                &mut after,
                "after-input",
                line,
                Some(&format!("2026-12-18T01:{:02}:00Z", line)),
                "ERROR",
                message,
            );
        }
        after.append_line(
            "after-input",
            10,
            r#"{"timestamp":"not-a-timestamp","level":"INFO","message":"ordinary"}"#,
        );
        after.append_line("after-input", 11, "unrecognized input");

        let result = compare_error_logs("before.log", &before.entries, "after.log", &after.entries);

        assert_eq!(result.before.source, "before.log");
        assert_eq!(result.before.record_count, 12);
        assert_eq!(result.before.error_record_count, 10);
        assert_eq!(result.before.unrecognized_records, 1);
        assert_eq!(
            result.before.timestamp_range.earliest.as_deref(),
            Some("2026-12-17T23:59:00Z")
        );
        assert_eq!(
            result.before.timestamp_range.latest.as_deref(),
            Some("2026-12-18T00:10:00Z")
        );
        assert_eq!(result.after.record_count, 11);
        assert_eq!(result.after.error_record_count, 9);
        assert_eq!(result.after.unrecognized_records, 1);
        assert_eq!(
            result.after.timestamp_range.earliest.as_deref(),
            Some("2026-12-18T01:01:00Z")
        );
        assert_eq!(
            result.after.timestamp_range.latest.as_deref(),
            Some("2026-12-18T01:09:00Z")
        );
        assert_eq!(result.rows.len(), 5);
        assert_eq!(result.counts.added, 1);
        assert_eq!(result.counts.removed, 1);
        assert_eq!(result.counts.increased, 1);
        assert_eq!(result.counts.decreased, 1);
        assert_eq!(result.counts.unchanged, 1);
        assert!(result
            .rows
            .windows(2)
            .all(|rows| rows[0].delta.unsigned_abs() >= rows[1].delta.unsigned_abs()));
        assert_eq!(
            result
                .rows
                .iter()
                .map(|row| row.normalized_key.as_str())
                .collect::<Vec<_>>(),
            [
                "removed request <request_id> gone",
                "added request <request_id> created",
                "decreased request <request_id> timeout",
                "increased request <request_id> failed",
                "unchanged request <request_id> stable",
            ]
        );

        let removed = error_log_row_with_message(&result, "removed request");
        assert_eq!(removed.kind, ErrorLogChangeKind::Removed);
        assert_eq!(removed.before_count, 3);
        assert_eq!(removed.after_count, 0);
        assert_eq!(removed.delta, -3);
        assert_eq!(removed.before.as_ref().unwrap().entries[0].line_number, 7);
        assert!(removed.after.is_none());

        let increased = error_log_row_with_message(&result, "increased request");
        assert_eq!(increased.kind, ErrorLogChangeKind::Increased);
        assert_eq!(increased.before_count, 2);
        assert_eq!(increased.after_count, 4);
        assert_eq!(increased.delta, 2);
        assert_eq!(increased.before.as_ref().unwrap().entries.len(), 2);
        assert_eq!(increased.after.as_ref().unwrap().entries[3].line_number, 4);

        let decreased = error_log_row_with_message(&result, "decreased request");
        assert_eq!(decreased.kind, ErrorLogChangeKind::Decreased);
        assert_eq!(decreased.before_count, 4);
        assert_eq!(decreased.after_count, 2);
        assert_eq!(decreased.delta, -2);

        let added = error_log_row_with_message(&result, "added request");
        assert_eq!(added.kind, ErrorLogChangeKind::Added);
        assert_eq!(added.delta, 2);
        assert!(added.before.is_none());
        assert_eq!(
            added.after.as_ref().unwrap().entries[0].source,
            "after-input"
        );

        let unchanged = error_log_row_with_message(&result, "unchanged request");
        assert_eq!(unchanged.kind, ErrorLogChangeKind::Unchanged);
        assert_eq!(unchanged.delta, 0);
    }

    #[test]
    fn error_log_comparison_defaults_to_all_error_levels_only() {
        let mut before = LogStore::new();
        let mut after = LogStore::new();
        for (index, level) in [
            "error", "fatal", "critical", "WARN", "INFO", "DEBUG", "TRACE",
        ]
        .into_iter()
        .enumerate()
        {
            append_error(
                &mut before,
                "before.log",
                index + 1,
                None,
                level,
                "same failure",
            );
            append_error(
                &mut after,
                "after.log",
                index + 1,
                None,
                &level.to_ascii_uppercase(),
                "same failure",
            );
        }

        let result = compare_error_logs("before.log", &before.entries, "after.log", &after.entries);

        assert_eq!(result.before.record_count, 7);
        assert_eq!(result.after.record_count, 7);
        assert_eq!(result.before.error_record_count, 3);
        assert_eq!(result.after.error_record_count, 3);
        assert_eq!(result.counts.unchanged, 3);
        assert_eq!(
            result
                .rows
                .iter()
                .map(|row| row.level.as_str())
                .collect::<Vec<_>>(),
            ["CRITICAL", "ERROR", "FATAL"]
        );
        assert!(result.rows.iter().all(|row| {
            row.kind == ErrorLogChangeKind::Unchanged
                && row.before_count == 1
                && row.after_count == 1
        }));
    }

    #[test]
    fn error_log_comparison_counts_missing_blank_and_unknown_levels_as_unrecognized() {
        let mut before = LogStore::new();
        let mut after = LogStore::new();
        for (store, source) in [(&mut before, "before.log"), (&mut after, "after.log")] {
            for (index, level) in [
                "TRACE", "debug", "INFO", " warn ", "WARNING", "ERROR", "fatal", "CRITICAL", "",
                "   ", "BOGUS",
            ]
            .into_iter()
            .enumerate()
            {
                append_error(store, source, index + 1, None, level, "same message");
            }
            store.append_line(source, 12, r#"{"message":"unclassified"}"#);
        }

        let result = compare_error_logs("before.log", &before.entries, "after.log", &after.entries);

        for side in [&result.before, &result.after] {
            assert_eq!(side.record_count, 12);
            assert_eq!(side.error_record_count, 3);
            assert_eq!(side.unrecognized_records, 4);
        }
        assert_eq!(result.counts.unchanged, 3);
        assert_eq!(result.rows.len(), 3);
    }

    #[test]
    fn error_log_comparison_merges_timestamp_changes_and_preserves_every_location() {
        let mut before = LogStore::new();
        let mut after = LogStore::new();
        for (store, side, date) in [
            (&mut before, "before", "2026-12-17"),
            (&mut after, "after", "2026-12-18"),
        ] {
            for (source, line_number, time) in [
                ("api.log", 40, "00:03:00"),
                ("worker.log", 3, "00:01:00"),
                ("api.log", 2, "00:04:00"),
                ("worker.log", 99, "00:02:00"),
            ] {
                let timestamp = format!("{date}T{time}Z");
                append_error(
                    store,
                    &format!("{side}/{source}"),
                    line_number,
                    Some(&timestamp),
                    "ERROR",
                    &format!("TimeoutError: operation failed at {timestamp}"),
                );
            }
        }

        let result = compare_error_logs("before.log", &before.entries, "after.log", &after.entries);

        assert_eq!(result.rows.len(), 1);
        let row = &result.rows[0];
        assert_eq!(row.kind, ErrorLogChangeKind::Unchanged);
        assert_eq!(row.before_count, 4);
        assert_eq!(row.after_count, 4);
        assert_eq!(
            row.normalized_key,
            "timeouterror: operation failed at <timestamp>"
        );
        for (group, store, date) in [
            (row.before.as_ref().unwrap(), &before, "2026-12-17"),
            (row.after.as_ref().unwrap(), &after, "2026-12-18"),
        ] {
            assert_eq!(group.count, 4);
            assert_eq!(group.first_timestamp, Some(format!("{date}T00:01:00Z")));
            assert_eq!(group.last_timestamp, Some(format!("{date}T00:04:00Z")));
            assert_eq!(
                serde_json::to_value(&group.entries).unwrap(),
                serde_json::to_value(&store.entries).unwrap()
            );
        }
    }

    #[test]
    fn error_log_comparison_keeps_distinct_types_bodies_and_colliding_display_keys() {
        let mut before = LogStore::new();
        let mut after = LogStore::new();
        for (index, raw) in [
            r#"{"level":"ERROR","error_type":"DatabaseError","message":"connection timeout"}"#,
            r#"{"level":"ERROR","error_type":"DatabaseError","message":"query timeout"}"#,
            r#"{"level":"ERROR","error_type":"NetworkError","message":"connection timeout"}"#,
            r#"{"level":"ERROR","error_type":"Thing: SubError","message":"detail"}"#,
            r#"{"level":"ERROR","message":"Thing: SubError: detail"}"#,
        ]
        .into_iter()
        .enumerate()
        {
            before.append_line("before.log", index + 11, raw);
            after.append_line("after.log", index + 21, raw);
        }

        let result = compare_error_logs("before.log", &before.entries, "after.log", &after.entries);

        assert_eq!(result.rows.len(), 5);
        assert_eq!(result.counts.unchanged, 5);
        assert_eq!(
            result
                .rows
                .iter()
                .map(|row| {
                    let group = row.before.as_ref().unwrap();
                    (
                        group.normalized_type.as_str(),
                        group.normalized_body.as_str(),
                    )
                })
                .collect::<Vec<_>>(),
            [
                ("", "thing: suberror: detail"),
                ("databaseerror", "connection timeout"),
                ("databaseerror", "query timeout"),
                ("networkerror", "connection timeout"),
                ("thing: suberror", "detail"),
            ]
        );
        assert_eq!(
            result
                .rows
                .iter()
                .filter(|row| row.normalized_key == "thing: suberror: detail")
                .count(),
            2
        );

        before.entries.reverse();
        after.entries.rotate_left(2);
        let reordered =
            compare_error_logs("before.log", &before.entries, "after.log", &after.entries);
        assert_eq!(
            serde_json::to_value(&reordered).unwrap(),
            serde_json::to_value(&result).unwrap()
        );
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
