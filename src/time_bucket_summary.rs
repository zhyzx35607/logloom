//! Fixed-width, UTC-aligned summaries of timestamped log entries.

use crate::time_navigation::parse_timestamp;
use crate::LogEntry;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TimeBucketSummary {
    pub window_seconds: u64,
    pub input_count: usize,
    pub timestamped_count: usize,
    pub untimestamped_count: usize,
    pub buckets: Vec<TimeBucketSummaryBucket>,
    pub peak_error_bucket: Option<TimeBucketSummaryPeak>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TimeBucketSummaryBucket {
    pub bucket_start: f64,
    pub bucket_end: f64,
    pub count: usize,
    pub levels: BTreeMap<String, usize>,
    pub unknown_level_count: usize,
    pub error_count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TimeBucketSummaryPeak {
    pub bucket_start: f64,
    pub bucket_end: f64,
    pub count: usize,
}

struct TimestampedEntry<'a> {
    entry: &'a LogEntry,
    bucket_start: f64,
}

/// Summarize entries in non-empty, epoch-aligned half-open time windows.
///
/// Timestamps are parsed with the same rules as time navigation. Entries with missing or invalid
/// timestamps are counted as untimestamped and omitted from the buckets. A peak is selected from
/// the non-empty buckets by error count, with the earliest bucket winning ties. A peak is absent
/// when there are no timestamped errors.
pub fn build_time_bucket_summary(
    entries: &[LogEntry],
    window_seconds: u64,
) -> Result<TimeBucketSummary, String> {
    if window_seconds == 0 {
        return Err("window_seconds must be greater than zero".to_string());
    }

    let width = window_seconds as f64;
    let mut timestamped = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(timestamp) = entry.timestamp.as_deref().and_then(parse_timestamp) else {
            continue;
        };
        let bucket_start = (timestamp / width).floor() * width;
        let bucket_start = if bucket_start == 0.0 {
            0.0
        } else {
            bucket_start
        };
        let bucket_end = bucket_start + width;
        if !bucket_start.is_finite() || !bucket_end.is_finite() {
            return Err("timestamp is outside the representable bucket range".to_string());
        }
        timestamped.push(TimestampedEntry {
            entry,
            bucket_start,
        });
    }

    timestamped.sort_by(|left, right| {
        left.bucket_start
            .total_cmp(&right.bucket_start)
            .then_with(|| left.entry.id.cmp(&right.entry.id))
    });

    let timestamped_count = timestamped.len();
    let mut buckets = Vec::<TimeBucketSummaryBucket>::new();
    for timestamped_entry in timestamped {
        let bucket_start = timestamped_entry.bucket_start;
        let is_new_bucket = buckets
            .last()
            .is_none_or(|bucket| !bucket.bucket_start.total_cmp(&bucket_start).is_eq());
        if is_new_bucket {
            buckets.push(TimeBucketSummaryBucket {
                bucket_start,
                bucket_end: bucket_start + width,
                count: 0,
                levels: BTreeMap::new(),
                unknown_level_count: 0,
                error_count: 0,
            });
        }

        let bucket = buckets.last_mut().expect("a bucket was just created");
        bucket.count += 1;
        if let Some(level) = normalized_level(timestamped_entry.entry) {
            *bucket.levels.entry(level.clone()).or_insert(0) += 1;
        } else {
            bucket.unknown_level_count += 1;
        }
        if is_error(timestamped_entry.entry) {
            bucket.error_count += 1;
        }
    }

    let mut peak_error_bucket = None;
    for bucket in &buckets {
        if bucket.error_count > 0
            && peak_error_bucket
                .as_ref()
                .is_none_or(|peak: &TimeBucketSummaryPeak| bucket.error_count > peak.count)
        {
            peak_error_bucket = Some(TimeBucketSummaryPeak {
                bucket_start: bucket.bucket_start,
                bucket_end: bucket.bucket_end,
                count: bucket.error_count,
            });
        }
    }

    Ok(TimeBucketSummary {
        window_seconds,
        input_count: entries.len(),
        timestamped_count,
        untimestamped_count: entries.len() - timestamped_count,
        buckets,
        peak_error_bucket,
    })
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
    normalized_level(entry)
        .is_some_and(|level| matches!(level.as_str(), "ERROR" | "FATAL" | "CRITICAL"))
}

#[cfg(test)]
mod tests {
    use super::build_time_bucket_summary;
    use crate::LogStore;

    #[test]
    fn groups_levels_and_error_counts_in_utc_epoch_windows() {
        let mut store = LogStore::new();
        store.append_line(
            "app.log",
            1,
            r#"{"timestamp":-1,"level":"info","message":"before epoch boundary"}"#,
        );
        store.append_line(
            "app.log",
            2,
            r#"{"timestamp":0,"level":"error","message":"first error"}"#,
        );
        store.append_line(
            "app.log",
            3,
            r#"{"timestamp":59,"level":" fatal ","message":"second error"}"#,
        );
        store.append_line(
            "app.log",
            4,
            r#"{"timestamp":60,"level":"custom","message":"other level"}"#,
        );
        store.append_line(
            "app.log",
            5,
            r#"{"timestamp":61,"level":"CRITICAL","message":"third error"}"#,
        );
        store.append_line("app.log", 6, r#"{"timestamp":62,"message":"no level"}"#);
        store.append_line("app.log", 7, "untimestamped message");

        let summary = build_time_bucket_summary(&store.entries, 60).unwrap();

        assert_eq!(summary.input_count, 7);
        assert_eq!(summary.timestamped_count, 6);
        assert_eq!(summary.untimestamped_count, 1);
        assert_eq!(summary.buckets.len(), 3);
        assert_eq!(summary.buckets[0].bucket_start, -60.0);
        assert_eq!(summary.buckets[0].bucket_end, 0.0);
        assert_eq!(summary.buckets[0].levels["INFO"], 1);
        assert_eq!(summary.buckets[1].bucket_start, 0.0);
        assert_eq!(summary.buckets[1].levels["ERROR"], 1);
        assert_eq!(summary.buckets[1].levels["FATAL"], 1);
        assert_eq!(summary.buckets[1].error_count, 2);
        assert_eq!(summary.buckets[2].bucket_start, 60.0);
        assert_eq!(summary.buckets[2].levels["CUSTOM"], 1);
        assert_eq!(summary.buckets[2].levels["CRITICAL"], 1);
        assert_eq!(summary.buckets[2].count, 3);
        assert_eq!(summary.buckets[2].unknown_level_count, 1);
        assert_eq!(summary.buckets[2].error_count, 1);
        assert_eq!(
            summary.peak_error_bucket.as_ref().unwrap().bucket_start,
            0.0
        );
        assert_eq!(summary.peak_error_bucket.as_ref().unwrap().count, 2);
    }

    #[test]
    fn uses_custom_fifteen_minute_window_and_earliest_peak_on_ties() {
        let mut store = LogStore::new();
        store.append_line(
            "app.log",
            1,
            r#"{"timestamp":900,"level":"ERROR","message":"first"}"#,
        );
        store.append_line(
            "app.log",
            2,
            r#"{"timestamp":1799,"level":"FATAL","message":"second"}"#,
        );
        store.append_line(
            "app.log",
            3,
            r#"{"timestamp":1800,"level":"CRITICAL","message":"third"}"#,
        );
        store.append_line(
            "app.log",
            4,
            r#"{"timestamp":1801,"level":"ERROR","message":"fourth"}"#,
        );

        let summary = build_time_bucket_summary(&store.entries, 900).unwrap();

        assert_eq!(summary.window_seconds, 900);
        assert_eq!(summary.buckets.len(), 2);
        assert_eq!(summary.buckets[0].bucket_start, 900.0);
        assert_eq!(summary.buckets[0].bucket_end, 1800.0);
        assert_eq!(summary.buckets[0].error_count, 2);
        assert_eq!(summary.buckets[1].bucket_start, 1800.0);
        assert_eq!(summary.buckets[1].error_count, 2);
        assert_eq!(
            summary.peak_error_bucket.as_ref().unwrap().bucket_start,
            900.0
        );
        assert_eq!(summary.peak_error_bucket.as_ref().unwrap().count, 2);
    }

    #[test]
    fn handles_empty_and_untimestamped_inputs_and_rejects_zero_window() {
        let empty = build_time_bucket_summary(&[], 60).unwrap();
        assert_eq!(empty.input_count, 0);
        assert!(empty.buckets.is_empty());
        assert!(empty.peak_error_bucket.is_none());

        let mut store = LogStore::new();
        store.append_line("app.log", 1, "no timestamp");
        store.append_line(
            "app.log",
            2,
            r#"{"timestamp":"invalid","level":"ERROR","message":"bad timestamp"}"#,
        );
        let summary = build_time_bucket_summary(&store.entries, 60).unwrap();
        assert_eq!(summary.input_count, 2);
        assert_eq!(summary.timestamped_count, 0);
        assert_eq!(summary.untimestamped_count, 2);
        assert!(summary.buckets.is_empty());
        assert!(summary.peak_error_bucket.is_none());

        assert!(build_time_bucket_summary(&store.entries, 0).is_err());
    }

    #[test]
    fn counts_errors_by_level_not_message_keywords() {
        let mut store = LogStore::new();
        store.append_line(
            "app.log",
            1,
            r#"{"timestamp":0,"level":"WARN","message":"request failed"}"#,
        );
        store.append_line(
            "app.log",
            2,
            r#"{"timestamp":1,"level":"INFO","message":"fatal error recovered"}"#,
        );
        store.append_line(
            "app.log",
            3,
            r#"{"timestamp":2,"level":"ERROR","message":"request failed"}"#,
        );

        let summary = build_time_bucket_summary(&store.entries, 60).unwrap();

        assert_eq!(summary.buckets[0].count, 3);
        assert_eq!(summary.buckets[0].error_count, 1);
        assert_eq!(summary.peak_error_bucket.as_ref().unwrap().count, 1);
    }
}
