//! 日志量时间分布统计。
//!
//! 这个模块只处理已经由 [`crate::LogStore`] 解析出的日志记录。调用方可以先按来源、
//! 关键词或级别筛选记录，再把筛选结果传给 [`build_volume_timeline`]，这样图表和结果列表
//! 使用同一组记录，时间柱点击后也能复用现有搜索入口。

use crate::time_navigation::parse_timestamp;
use crate::LogEntry;
use serde::Serialize;
use std::collections::BTreeMap;
use std::str::FromStr;

const MINUTE_SECONDS: f64 = 60.0;
const HOUR_SECONDS: f64 = 3_600.0;

/// 时间分桶的粒度。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VolumeTimelineGranularity {
    #[default]
    Minute,
    Hour,
}

impl VolumeTimelineGranularity {
    /// 返回一个适合网页标签和查询参数的中文名称。
    pub const fn label(self) -> &'static str {
        match self {
            Self::Minute => "分钟",
            Self::Hour => "小时",
        }
    }

    /// 返回每个时间柱覆盖的秒数。
    pub const fn seconds(self) -> f64 {
        match self {
            Self::Minute => MINUTE_SECONDS,
            Self::Hour => HOUR_SECONDS,
        }
    }
}

impl FromStr for VolumeTimelineGranularity {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "minute" | "minutes" | "min" | "分钟" | "分" => Ok(Self::Minute),
            "hour" | "hours" | "hr" | "小时" | "时" => Ok(Self::Hour),
            value => Err(format!("不支持的时间粒度：{value}，可选分钟或小时")),
        }
    }
}

/// 一个完整的时间分布结果。
#[derive(Clone, Debug, Default, Serialize)]
pub struct VolumeTimeline {
    /// 实际使用的粒度，便于网页在切换后更新选择状态。
    pub granularity: VolumeTimelineGranularity,
    /// 按时间顺序排列的柱。空柱也会保留，便于图表准确表示时间间隔。
    pub buckets: Vec<VolumeBucket>,
    /// 成功识别时间戳的记录数。
    pub timestamped_count: usize,
    /// 没有可解析时间戳的记录数。
    pub untimestamped_count: usize,
    /// 没有时间戳字段或可识别时间文本的记录数。
    pub missing_timestamp_count: usize,
    /// 提供了时间戳字段但无法解析的记录数。
    pub invalid_timestamp_count: usize,
    /// 未识别时间戳记录的原始日志 ID，可直接交给现有搜索结果或上下文入口。
    #[serde(skip_serializing)]
    pub untimestamped_ids: Vec<usize>,
    /// 所有可识别记录的级别汇总。
    pub level_counts: BTreeMap<String, usize>,
    /// 第一个时间柱的起点。没有可识别记录时为空。
    pub start: Option<f64>,
    /// 最后一个时间柱的结束点，为半开区间终点。
    pub end: Option<f64>,
}

/// 一个固定分钟或小时区间内的日志量和级别统计。
#[derive(Clone, Debug, Default, Serialize)]
pub struct VolumeBucket {
    pub index: usize,
    /// 区间起点，Unix 秒，包含该起点。
    pub start: f64,
    /// 区间终点，Unix 秒，不包含该终点。
    pub end: f64,
    pub count: usize,
    /// 级别名称统一为大写，键对应现有级别筛选值。
    pub levels: BTreeMap<String, usize>,
    /// 没有解析出级别的记录数量。
    pub unknown_level_count: usize,
    /// 按现有日志语义识别出的异常数量。
    pub errors: usize,
    pub first_id: Option<usize>,
    pub last_id: Option<usize>,
    pub first_error_id: Option<usize>,
    pub last_error_id: Option<usize>,
}

/// 根据日志记录生成分钟或小时分布图数据。
///
/// 时间戳通过现有 `time_navigation::parse_timestamp` 解析，因此 JSON 字段、ISO 时间和
/// Unix 秒/毫秒/微秒/纳秒值都与日志搜索使用相同的识别规则。时间柱按 UTC Unix 时间边界
/// 对齐，区间使用 `[start, end)` 语义。未识别时间戳的日志不进入柱，但会保留 ID 列表。
pub fn build_volume_timeline<'a>(
    entries: impl IntoIterator<Item = &'a LogEntry>,
    granularity: VolumeTimelineGranularity,
) -> VolumeTimeline {
    let entries = entries.into_iter();
    let mut timestamped = Vec::with_capacity(entries.size_hint().0);
    let mut untimestamped_ids = Vec::new();
    let mut missing_timestamp_count = 0;
    let mut invalid_timestamp_count = 0;
    for entry in entries {
        match entry.timestamp.as_deref().and_then(parse_timestamp) {
            Some(timestamp) if timestamp.is_finite() => timestamped.push((entry, timestamp)),
            _ => {
                untimestamped_ids.push(entry.id);
                if entry.timestamp.is_some()
                    || crate::find_field(&entry.fields, &["timestamp", "@timestamp", "time", "ts"])
                        .is_some()
                {
                    invalid_timestamp_count += 1;
                } else {
                    missing_timestamp_count += 1;
                }
            }
        }
    }

    let mut level_counts = BTreeMap::new();
    for (entry, _) in &timestamped {
        if let Some(level) = normalized_level(entry) {
            *level_counts.entry(level).or_insert(0) += 1;
        }
    }

    let Some(minimum) = timestamped
        .iter()
        .map(|(_, timestamp)| *timestamp)
        .reduce(f64::min)
    else {
        return VolumeTimeline {
            granularity,
            buckets: Vec::new(),
            timestamped_count: 0,
            untimestamped_count: untimestamped_ids.len(),
            missing_timestamp_count,
            invalid_timestamp_count,
            untimestamped_ids,
            level_counts,
            start: None,
            end: None,
        };
    };
    let maximum = timestamped
        .iter()
        .map(|(_, timestamp)| *timestamp)
        .reduce(f64::max)
        .unwrap_or(minimum);
    let timestamped_count = timestamped.len();
    let width = granularity.seconds();
    let start = floor_to_bucket(minimum, width);
    let last_start = floor_to_bucket(maximum, width);
    // The input timestamps are finite, and the ranges used by the parser are within practical
    // Unix limits. Saturating conversion keeps a malformed extreme value from wrapping an index.
    let bucket_count = ((last_start - start) / width)
        .floor()
        .max(0.0)
        .min(usize::MAX as f64 - 1.0) as usize
        + 1;
    let mut buckets = (0..bucket_count)
        .map(|index| {
            let bucket_start = start + width * index as f64;
            VolumeBucket {
                index,
                start: bucket_start,
                end: bucket_start + width,
                ..VolumeBucket::default()
            }
        })
        .collect::<Vec<_>>();

    for (entry, timestamp) in timestamped {
        let index = (((timestamp - start) / width).floor() as usize).min(bucket_count - 1);
        let bucket = &mut buckets[index];
        bucket.count += 1;
        set_id_bounds(&mut bucket.first_id, &mut bucket.last_id, entry.id);
        if let Some(level) = normalized_level(entry) {
            *bucket.levels.entry(level).or_insert(0) += 1;
        } else {
            bucket.unknown_level_count += 1;
        }
        if is_error(entry) {
            bucket.errors += 1;
            set_id_bounds(
                &mut bucket.first_error_id,
                &mut bucket.last_error_id,
                entry.id,
            );
        }
    }

    VolumeTimeline {
        granularity,
        buckets,
        timestamped_count,
        untimestamped_count: untimestamped_ids.len(),
        missing_timestamp_count,
        invalid_timestamp_count,
        untimestamped_ids,
        level_counts,
        start: Some(start),
        end: Some(start + width * bucket_count as f64),
    }
}

/// 按时间跨度选择默认粒度。跨度不超过六小时使用分钟，否则使用小时。
pub fn recommended_granularity<'a>(
    entries: impl IntoIterator<Item = &'a LogEntry>,
) -> VolumeTimelineGranularity {
    let mut timestamps = entries
        .into_iter()
        .filter_map(|entry| entry.timestamp.as_deref().and_then(parse_timestamp))
        .filter(|timestamp| timestamp.is_finite());
    let Some(first) = timestamps.next() else {
        return VolumeTimelineGranularity::Minute;
    };
    let (minimum, maximum) = timestamps.fold((first, first), |(minimum, maximum), timestamp| {
        (minimum.min(timestamp), maximum.max(timestamp))
    });
    if maximum - minimum <= 6.0 * HOUR_SECONDS {
        VolumeTimelineGranularity::Minute
    } else {
        VolumeTimelineGranularity::Hour
    }
}

fn floor_to_bucket(timestamp: f64, width: f64) -> f64 {
    (timestamp / width).floor() * width
}

fn set_id_bounds(first: &mut Option<usize>, last: &mut Option<usize>, id: usize) {
    if first.is_none_or(|current| id < current) {
        *first = Some(id);
    }
    if last.is_none_or(|current| id > current) {
        *last = Some(id);
    }
}

fn normalized_level(entry: &LogEntry) -> Option<String> {
    entry
        .level
        .as_deref()
        .map(str::trim)
        .filter(|level| !level.is_empty())
        .map(str::to_ascii_uppercase)
}

fn is_error(entry: &LogEntry) -> bool {
    let level_is_error = normalized_level(entry)
        .is_some_and(|level| matches!(level.as_str(), "ERROR" | "FATAL" | "CRITICAL"));
    let text = format!(
        "{} {}",
        entry.level.as_deref().unwrap_or_default(),
        entry.raw
    )
    .to_ascii_lowercase();
    level_is_error
        || ["panic", "fatal", "error", "exception", "failed", "failure"]
            .iter()
            .any(|keyword| text.contains(keyword))
}

#[cfg(test)]
mod tests {
    use super::{build_volume_timeline, recommended_granularity, VolumeTimelineGranularity};
    use crate::LogStore;

    #[test]
    fn groups_by_minute_and_counts_levels_and_errors() {
        let mut store = LogStore::new();
        store.append_line(
            "app.log",
            1,
            r#"{"timestamp":"2026-12-10T10:00:03Z","level":"info","msg":"ready"}"#,
        );
        store.append_line(
            "app.log",
            2,
            r#"{"timestamp":"2026-12-10T10:00:59Z","level":"ERROR","msg":"failed"}"#,
        );
        store.append_line(
            "app.log",
            3,
            r#"{"timestamp":"2026-12-10T10:02:00Z","msg":"no level"}"#,
        );
        store.append_line("app.log", 4, "没有时间戳的原始日志");

        let timeline = build_volume_timeline(&store.entries, VolumeTimelineGranularity::Minute);
        assert_eq!(timeline.timestamped_count, 3);
        assert_eq!(timeline.untimestamped_count, 1);
        assert_eq!(timeline.untimestamped_ids, vec![3]);
        assert_eq!(timeline.buckets.len(), 3);
        assert_eq!(timeline.buckets[0].count, 2);
        assert_eq!(timeline.buckets[0].levels["INFO"], 1);
        assert_eq!(timeline.buckets[0].errors, 1);
        assert_eq!(timeline.buckets[2].unknown_level_count, 1);
        assert_eq!(timeline.level_counts["ERROR"], 1);
    }

    #[test]
    fn keeps_empty_hours_and_can_recommend_hour_for_long_ranges() {
        let mut store = LogStore::new();
        store.append_line("app.log", 1, "2026-12-10T08:01:00Z WARN last");
        store.append_line("app.log", 2, "2026-12-10T00:01:00Z INFO first");

        assert_eq!(
            recommended_granularity(&store.entries),
            VolumeTimelineGranularity::Hour
        );
        let timeline = build_volume_timeline(&store.entries, VolumeTimelineGranularity::Hour);
        assert_eq!(timeline.buckets.len(), 9);
        assert_eq!(timeline.buckets[1].count, 0);
        assert_eq!(timeline.buckets[8].levels["WARN"], 1);
    }

    #[test]
    fn parses_timestamp_values_with_existing_parser_rules() {
        let mut store = LogStore::new();
        store.append_line("app.log", 1, "1702209600000 INFO epoch milliseconds");
        store.append_line("app.log", 2, r#"{"timestamp":"not-a-time","level":"info"}"#);

        let timeline = build_volume_timeline(&store.entries, VolumeTimelineGranularity::Hour);
        assert_eq!(timeline.timestamped_count, 1);
        assert_eq!(timeline.untimestamped_count, 1);
        assert_eq!(timeline.untimestamped_ids, vec![1]);
    }

    #[test]
    fn distinguishes_missing_and_invalid_timestamps_with_and_without_buckets() {
        let mut store = LogStore::new();
        for (index, raw) in [
            r#"{"level":"INFO","message":"missing JSON timestamp"}"#,
            "INFO missing text timestamp",
            r#"{"timestamp":"not-a-time","level":"INFO"}"#,
            "time=not-a-time level=INFO",
            r#"{"timestamp":"","level":"INFO"}"#,
        ]
        .into_iter()
        .enumerate()
        {
            store.append_line("app.log", index + 1, raw);
        }

        for timestamped_count in 0..=1 {
            let timeline = build_volume_timeline(&store.entries, VolumeTimelineGranularity::Minute);
            assert_eq!(timeline.timestamped_count, timestamped_count);
            assert_eq!(timeline.missing_timestamp_count, 2);
            assert_eq!(timeline.invalid_timestamp_count, 3);
            assert_eq!(timeline.untimestamped_count, 5);
            assert_eq!(timeline.untimestamped_ids, vec![0, 1, 2, 3, 4]);
            assert_eq!(timeline.buckets.len(), timestamped_count);
            store.append_line("app.log", 6, "2026-12-14T10:00:00Z INFO valid timestamp");
        }
    }
}
