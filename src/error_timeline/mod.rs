//! Fixed-width aggregation of error-level log entries.

use crate::error_groups::{filter_error_entries, ErrorGroupFilter};
use crate::time_navigation::parse_timestamp;
use crate::LogEntry;
use serde::Serialize;
use std::collections::BTreeMap;

/// Filters and time-bucket width used to build an error timeline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorTimelineFilter {
    pub window_seconds: u64,
    pub source: Option<String>,
    pub service: Option<String>,
    pub level: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// An error-level log entry retained in an error timeline.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorTimelineRecord {
    pub source: String,
    pub line_number: usize,
    pub raw: String,
    pub timestamp: Option<f64>,
    pub level: String,
}

/// Error records whose timestamps fall within one epoch-aligned interval.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorTimelineBucket {
    /// Inclusive interval start, in Unix seconds.
    pub bucket_start: f64,
    /// Exclusive interval end, in Unix seconds.
    pub bucket_end: f64,
    /// First record timestamp in the bucket, in Unix seconds.
    pub first_timestamp: f64,
    /// Last record timestamp in the bucket, in Unix seconds.
    pub last_timestamp: f64,
    pub count: usize,
    pub records: Vec<ErrorTimelineRecord>,
}

/// Error timeline output, including matching records without a usable bucket timestamp.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ErrorTimeline {
    pub window_seconds: u64,
    pub matched_count: usize,
    pub timestamped_count: usize,
    pub untimestamped_count: usize,
    pub buckets: Vec<ErrorTimelineBucket>,
    pub untimestamped_records: Vec<ErrorTimelineRecord>,
}

/// Filter error-level entries and aggregate timestamped entries into fixed epoch buckets.
///
/// Only `ERROR`, `FATAL`, and `CRITICAL` entries are considered. Time bounds are inclusive,
/// matching [`crate::error_groups::filter_error_entries`]. Entries without a parseable
/// timestamp are returned separately when no time bound excludes them.
pub fn build_error_timeline(
    entries: &[LogEntry],
    filter: &ErrorTimelineFilter,
) -> Result<ErrorTimeline, String> {
    if filter.window_seconds == 0 {
        return Err("时间窗口必须大于 0".to_string());
    }

    let filtered = filter_error_entries(
        entries,
        &ErrorGroupFilter {
            source: filter.source.clone(),
            service: filter.service.clone(),
            level: filter.level.clone(),
            from: filter.from.clone(),
            to: filter.to.clone(),
        },
    );

    let mut buckets = BTreeMap::<i64, Vec<(f64, ErrorTimelineRecord)>>::new();
    let mut untimestamped_records = Vec::new();
    for entry in filtered {
        let timestamp = entry
            .timestamp
            .as_deref()
            .and_then(parse_timestamp)
            .filter(|timestamp| timestamp.is_finite());
        let level = entry
            .level
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        let record = ErrorTimelineRecord {
            source: entry.source,
            line_number: entry.line_number,
            raw: entry.raw,
            timestamp,
            level,
        };

        let Some(timestamp) = timestamp else {
            untimestamped_records.push(record);
            continue;
        };
        let bucket_index = (timestamp / filter.window_seconds as f64).floor();
        if !bucket_index.is_finite()
            || bucket_index < i64::MIN as f64
            || bucket_index >= i64::MAX as f64
        {
            untimestamped_records.push(record);
            continue;
        }
        buckets
            .entry(bucket_index as i64)
            .or_default()
            .push((timestamp, record));
    }

    let mut timestamped_count = 0;
    let buckets = buckets
        .into_iter()
        .map(|(bucket_index, mut records)| {
            records.sort_by(|left, right| {
                left.0
                    .total_cmp(&right.0)
                    .then_with(|| left.1.source.cmp(&right.1.source))
                    .then_with(|| left.1.line_number.cmp(&right.1.line_number))
            });
            let first_timestamp = records
                .first()
                .map(|(timestamp, _)| *timestamp)
                .expect("a bucket is created with at least one record");
            let last_timestamp = records
                .last()
                .map(|(timestamp, _)| *timestamp)
                .expect("a bucket is created with at least one record");
            let count = records.len();
            timestamped_count += count;
            let bucket_start = bucket_index as f64 * filter.window_seconds as f64;
            ErrorTimelineBucket {
                bucket_start,
                bucket_end: bucket_start + filter.window_seconds as f64,
                first_timestamp,
                last_timestamp,
                count,
                records: records.into_iter().map(|(_, record)| record).collect(),
            }
        })
        .collect::<Vec<_>>();
    let untimestamped_count = untimestamped_records.len();

    Ok(ErrorTimeline {
        window_seconds: filter.window_seconds,
        matched_count: timestamped_count + untimestamped_count,
        timestamped_count,
        untimestamped_count,
        buckets,
        untimestamped_records,
    })
}

#[cfg(test)]
mod tests {
    use super::{build_error_timeline, ErrorTimelineFilter};
    use crate::LogStore;

    fn log_store() -> LogStore {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2024-01-01T00:00:59Z","level":"FATAL","msg":"last in first bucket"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2024-01-01T00:00:10Z","level":"error","msg":"first in first bucket"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2024-01-01T00:01:00Z","level":"CRITICAL","msg":"next bucket"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"timestamp":"2024-01-01T00:01:10Z","level":"WARN","msg":"not an error"}"#,
        );
        store.append_line("api.log", 5, r#"{"level":"ERROR","msg":"no timestamp"}"#);
        store.append_line(
            "worker.log",
            1,
            r#"{"timestamp":"2024-01-01T00:00:20Z","level":"ERROR","service":"worker","msg":"other source"}"#,
        );
        store
    }

    #[test]
    fn buckets_error_levels_and_preserves_chronological_records() {
        let store = log_store();
        let timeline = build_error_timeline(
            &store.entries,
            &ErrorTimelineFilter {
                window_seconds: 60,
                ..ErrorTimelineFilter::default()
            },
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 5);
        assert_eq!(timeline.timestamped_count, 4);
        assert_eq!(timeline.untimestamped_count, 1);
        assert_eq!(timeline.buckets.len(), 2);
        assert_eq!(timeline.buckets[0].count, 3);
        assert_eq!(timeline.buckets[0].records[0].line_number, 2);
        assert_eq!(timeline.buckets[0].records[1].source, "worker.log");
        assert_eq!(timeline.buckets[0].records[1].line_number, 1);
        assert_eq!(timeline.buckets[0].records[2].source, "api.log");
        assert_eq!(timeline.buckets[0].records[2].line_number, 1);
        assert_eq!(timeline.buckets[0].records[0].level, "ERROR");
        assert!(timeline.buckets[0].records[0].timestamp.is_some());
        assert_eq!(timeline.buckets[1].count, 1);
        assert_eq!(timeline.buckets[1].records[0].level, "CRITICAL");
        assert_eq!(timeline.untimestamped_records[0].line_number, 5);
        assert!(timeline.untimestamped_records[0].timestamp.is_none());
    }

    #[test]
    fn applies_source_level_and_inclusive_time_bounds() {
        let store = log_store();
        let timeline = build_error_timeline(
            &store.entries,
            &ErrorTimelineFilter {
                window_seconds: 60,
                source: Some("api.log".to_string()),
                level: Some("fatal".to_string()),
                from: Some("2024-01-01T00:00:59Z".to_string()),
                to: Some("2024-01-01T00:00:59Z".to_string()),
                ..ErrorTimelineFilter::default()
            },
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 1);
        assert_eq!(timeline.buckets.len(), 1);
        assert_eq!(timeline.buckets[0].records[0].line_number, 1);
        assert_eq!(timeline.buckets[0].records[0].level, "FATAL");
    }

    #[test]
    fn applies_service_filter_case_insensitively() {
        let store = log_store();
        let timeline = build_error_timeline(
            &store.entries,
            &ErrorTimelineFilter {
                window_seconds: 60,
                service: Some("WORKER".to_string()),
                ..ErrorTimelineFilter::default()
            },
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 1);
        assert_eq!(timeline.buckets[0].records[0].source, "worker.log");
    }

    #[test]
    fn keeps_unparseable_timestamps_separate_and_excludes_them_with_time_bounds() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"invalid","level":"ERROR","msg":"invalid timestamp"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"ERROR","msg":"missing timestamp"}"#,
        );

        let timeline = build_error_timeline(
            &store.entries,
            &ErrorTimelineFilter {
                window_seconds: 60,
                ..ErrorTimelineFilter::default()
            },
        )
        .unwrap();
        assert_eq!(timeline.matched_count, 2);
        assert_eq!(timeline.timestamped_count, 0);
        assert_eq!(timeline.untimestamped_count, 2);
        assert!(timeline.buckets.is_empty());
        assert!(timeline
            .untimestamped_records
            .iter()
            .all(|record| record.timestamp.is_none()));

        let bounded = build_error_timeline(
            &store.entries,
            &ErrorTimelineFilter {
                window_seconds: 60,
                from: Some("2024-01-01".to_string()),
                ..ErrorTimelineFilter::default()
            },
        )
        .unwrap();
        assert_eq!(bounded.matched_count, 0);
        assert!(bounded.untimestamped_records.is_empty());
    }

    #[test]
    fn aligns_negative_and_boundary_timestamps_to_epoch() {
        let mut store = LogStore::new();
        for (line_number, timestamp) in [(1, "-1"), (2, "0"), (3, "60")] {
            store.append_line(
                "api.log",
                line_number,
                format!(r#"{{"timestamp":"{timestamp}","level":"ERROR"}}"#),
            );
        }
        let timeline = build_error_timeline(
            &store.entries,
            &ErrorTimelineFilter {
                window_seconds: 60,
                ..ErrorTimelineFilter::default()
            },
        )
        .unwrap();

        assert_eq!(timeline.buckets.len(), 3);
        assert_eq!(timeline.buckets[0].bucket_start, -60.0);
        assert_eq!(timeline.buckets[0].bucket_end, 0.0);
        assert_eq!(timeline.buckets[1].bucket_start, 0.0);
        assert_eq!(timeline.buckets[1].bucket_end, 60.0);
        assert_eq!(timeline.buckets[2].bucket_start, 60.0);
        assert_eq!(timeline.buckets[2].first_timestamp, 60.0);
        assert_eq!(timeline.buckets[2].last_timestamp, 60.0);
    }

    #[test]
    fn rejects_a_zero_second_window() {
        let error = build_error_timeline(&[], &ErrorTimelineFilter::default()).unwrap_err();
        assert_eq!(error, "时间窗口必须大于 0");
    }
}
