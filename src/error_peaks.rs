//! Identify the busiest fixed-width time buckets containing error logs.

use crate::error_groups::{filter_error_entries, ErrorGroupFilter};
use crate::time_navigation::parse_timestamp;
use crate::LogEntry;
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum ErrorPeakGranularity {
    #[serde(rename = "1m")]
    #[default]
    OneMinute,
    #[serde(rename = "5m")]
    FiveMinutes,
}

impl ErrorPeakGranularity {
    pub fn seconds(self) -> u64 {
        match self {
            Self::OneMinute => 60,
            Self::FiveMinutes => 300,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OneMinute => "1m",
            Self::FiveMinutes => "5m",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorPeakBucket {
    pub bucket_start: f64,
    pub count: usize,
    pub first_source: String,
    pub first_line_number: usize,
    pub representative_raw: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorPeakStatsBasis {
    #[default]
    ParsedErrorLevelEntries,
}

/// Selects a UTC-aligned aggregation window and optional inclusive timestamp bounds.
///
/// Bounds are epoch seconds, parsed with the same timestamp rules used by log search.
/// Timestamped errors outside the selected range are excluded from totals. Errors
/// without parseable timestamps are always counted separately because they cannot
/// be assigned to a time window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ErrorPeaksFilter {
    pub granularity: ErrorPeakGranularity,
    pub from: Option<f64>,
    pub to: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorPeaks {
    pub granularity: ErrorPeakGranularity,
    pub stats_basis: ErrorPeakStatsBasis,
    pub total_error_count: usize,
    pub timestamped_error_count: usize,
    pub untimestamped_error_count: usize,
    pub peaks: Vec<ErrorPeakBucket>,
}

struct TimestampedError {
    bucket_start: f64,
    timestamp: f64,
    input_index: usize,
    source: String,
    line_number: usize,
    raw: String,
}

/// Rank every non-empty time bucket by its number of error-level entries.
///
/// Buckets are aligned to Unix epoch boundaries (UTC). Entries without a valid
/// timestamp are included in `total_error_count` but not in a time bucket. Ties
/// are ordered chronologically, and each bucket's representative location and raw
/// record come from its earliest timestamp (input order breaks timestamp ties).
pub fn build_error_peaks(entries: &[LogEntry], granularity: ErrorPeakGranularity) -> ErrorPeaks {
    build_error_peaks_with_filter(
        entries,
        &ErrorPeaksFilter {
            granularity,
            ..ErrorPeaksFilter::default()
        },
    )
}

/// Rank every non-empty UTC-aligned bucket after applying optional inclusive bounds.
///
/// Statistics are based on entries whose parsed level is ERROR, FATAL, or CRITICAL.
/// Timestamped errors are selected by the inclusive bounds. Untimestamped errors
/// remain in `total_error_count` and are reported separately because they cannot be
/// assigned to a time window.
pub fn build_error_peaks_with_filter(
    entries: &[LogEntry],
    filter: &ErrorPeaksFilter,
) -> ErrorPeaks {
    let errors = filter_error_entries(entries, &ErrorGroupFilter::default());
    let granularity_seconds = filter.granularity.seconds() as f64;
    let mut timestamped = Vec::new();
    let mut untimestamped_error_count = 0;

    for (input_index, entry) in errors.iter().enumerate() {
        let timestamp = entry
            .timestamp
            .as_deref()
            .and_then(parse_timestamp)
            .filter(|timestamp| timestamp.is_finite());
        let Some(timestamp) = timestamp else {
            untimestamped_error_count += 1;
            continue;
        };
        if filter.from.is_some_and(|from| timestamp < from)
            || filter.to.is_some_and(|to| timestamp > to)
        {
            continue;
        }
        let bucket_start = (timestamp / granularity_seconds).floor() * granularity_seconds;
        let bucket_start = if bucket_start == 0.0 {
            0.0
        } else {
            bucket_start
        };
        if !bucket_start.is_finite() {
            untimestamped_error_count += 1;
            continue;
        }
        timestamped.push(TimestampedError {
            bucket_start,
            timestamp,
            input_index,
            source: entry.source.clone(),
            line_number: entry.line_number,
            raw: entry.raw.clone(),
        });
    }

    timestamped.sort_by(|left, right| {
        left.bucket_start
            .total_cmp(&right.bucket_start)
            .then_with(|| left.timestamp.total_cmp(&right.timestamp))
            .then_with(|| left.input_index.cmp(&right.input_index))
    });

    let timestamped_error_count = timestamped.len();
    let mut buckets = Vec::new();
    let mut index = 0;
    while index < timestamped.len() {
        let bucket_start = timestamped[index].bucket_start;
        let first = &timestamped[index];
        let mut count = 0;
        while index < timestamped.len()
            && timestamped[index]
                .bucket_start
                .total_cmp(&bucket_start)
                .is_eq()
        {
            count += 1;
            index += 1;
        }
        buckets.push(ErrorPeakBucket {
            bucket_start,
            count,
            first_source: first.source.clone(),
            first_line_number: first.line_number,
            representative_raw: first.raw.clone(),
        });
    }

    buckets.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.bucket_start.total_cmp(&right.bucket_start))
    });

    ErrorPeaks {
        granularity: filter.granularity,
        stats_basis: ErrorPeakStatsBasis::ParsedErrorLevelEntries,
        total_error_count: timestamped_error_count + untimestamped_error_count,
        timestamped_error_count,
        untimestamped_error_count,
        peaks: buckets,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        build_error_peaks, build_error_peaks_with_filter, ErrorPeakGranularity,
        ErrorPeakStatsBasis, ErrorPeaksFilter,
    };
    use crate::LogStore;

    #[test]
    fn groups_json_and_plain_text_errors_into_utc_minute_peaks() {
        let mut store = LogStore::new();
        store.append_line(
            "json.log",
            8,
            r#"{"timestamp":"2024-01-01T01:00:05+01:00","level":"ERROR","message":"first"}"#,
        );
        store.append_line("plain.log", 23, "2024-01-01T00:00:20Z ERROR second");
        store.append_line(
            "later.log",
            4,
            r#"{"timestamp":"2024-01-01T00:01:00Z","level":"FATAL","message":"later"}"#,
        );

        let peaks = build_error_peaks(&store.entries, ErrorPeakGranularity::OneMinute);

        assert_eq!(peaks.total_error_count, 3);
        assert_eq!(peaks.timestamped_error_count, 3);
        assert_eq!(peaks.untimestamped_error_count, 0);
        assert_eq!(peaks.peaks.len(), 2);
        assert_eq!(peaks.peaks[0].bucket_start, 1_704_067_200.0);
        assert_eq!(peaks.peaks[0].count, 2);
        assert_eq!(peaks.peaks[0].first_source, "json.log");
        assert_eq!(peaks.peaks[0].first_line_number, 8);
        assert_eq!(peaks.peaks[1].bucket_start, 1_704_067_260.0);
        assert_eq!(peaks.peaks[1].count, 1);
        assert_eq!(peaks.peaks[1].first_source, "later.log");
        assert_eq!(peaks.peaks[1].first_line_number, 4);
    }

    #[test]
    fn uses_floor_for_negative_timestamps_and_includes_bucket_boundaries() {
        let mut store = LogStore::new();
        store.append_line(
            "negative.log",
            1,
            r#"{"timestamp":-1,"level":"ERROR","message":"negative"}"#,
        );
        store.append_line(
            "boundary.log",
            2,
            r#"{"timestamp":-60,"level":"ERROR","message":"boundary"}"#,
        );
        store.append_line(
            "zero.log",
            3,
            r#"{"timestamp":0,"level":"ERROR","message":"zero"}"#,
        );

        let peaks = build_error_peaks(&store.entries, ErrorPeakGranularity::OneMinute);

        assert_eq!(peaks.peaks.len(), 2);
        assert_eq!(peaks.peaks[0].bucket_start, -60.0);
        assert_eq!(peaks.peaks[0].count, 2);
        assert_eq!(peaks.peaks[0].first_line_number, 2);
        assert_eq!(peaks.peaks[1].bucket_start, 0.0);
        assert_eq!(peaks.peaks[1].count, 1);
    }

    #[test]
    fn groups_negative_zero_with_zero() {
        let mut store = LogStore::new();
        store.append_line(
            "negative-zero.log",
            1,
            r#"{"timestamp":-0.0,"level":"ERROR","message":"negative zero"}"#,
        );
        store.append_line(
            "zero.log",
            2,
            r#"{"timestamp":0.0,"level":"ERROR","message":"zero"}"#,
        );

        let peaks = build_error_peaks(&store.entries, ErrorPeakGranularity::OneMinute);

        assert_eq!(peaks.peaks.len(), 1);
        assert_eq!(peaks.peaks[0].bucket_start, 0.0);
        assert_eq!(peaks.peaks[0].count, 2);
    }

    #[test]
    fn counts_invalid_timestamps_and_ignores_non_errors() {
        let mut store = LogStore::new();
        store.append_line(
            "invalid.log",
            5,
            r#"{"timestamp":"not-a-time","level":"ERROR","message":"invalid"}"#,
        );
        store.append_line(
            "missing.log",
            9,
            r#"{"level":"CRITICAL","message":"missing"}"#,
        );
        store.append_line(
            "info.log",
            1,
            r#"{"timestamp":0,"level":"INFO","message":"not an error"}"#,
        );

        let peaks = build_error_peaks(&store.entries, ErrorPeakGranularity::FiveMinutes);

        assert_eq!(peaks.total_error_count, 2);
        assert_eq!(
            peaks.stats_basis,
            ErrorPeakStatsBasis::ParsedErrorLevelEntries
        );
        assert_eq!(peaks.timestamped_error_count, 0);
        assert_eq!(peaks.untimestamped_error_count, 2);
        assert!(peaks.peaks.is_empty());
        assert_eq!(
            build_error_peaks(&[], ErrorPeakGranularity::OneMinute).total_error_count,
            0
        );
    }

    #[test]
    fn ranks_every_bucket_by_count_then_timestamp() {
        let mut store = LogStore::new();
        store.append_line(
            "late.log",
            6,
            r#"{"timestamp":"2024-01-01T00:05:10Z","level":"ERROR","message":"later bucket first"}"#,
        );
        store.append_line(
            "early-more.log",
            9,
            r#"{"timestamp":"2024-01-01T00:00:40Z","level":"ERROR","message":"early bucket more"}"#,
        );
        store.append_line(
            "early.log",
            3,
            r#"{"timestamp":"2024-01-01T00:00:30Z","level":"ERROR","message":"early bucket"}"#,
        );

        let peaks = build_error_peaks(&store.entries, ErrorPeakGranularity::FiveMinutes);

        assert_eq!(peaks.peaks.len(), 2);
        assert_eq!(peaks.peaks[0].bucket_start, 1_704_067_200.0);
        assert_eq!(peaks.peaks[0].count, 2);
        assert_eq!(peaks.peaks[0].first_source, "early.log");
        assert_eq!(peaks.peaks[1].bucket_start, 1_704_067_500.0);
        assert_eq!(peaks.peaks[1].count, 1);
        assert_eq!(peaks.peaks[1].first_source, "late.log");
    }

    #[test]
    fn defaults_to_one_minute_and_filters_inclusive_bounds() {
        let mut store = LogStore::new();
        store.append_line("before.log", 1, r#"{"timestamp":59,"level":"ERROR"}"#);
        store.append_line("from.log", 2, r#"{"timestamp":60,"level":"ERROR"}"#);
        store.append_line("to.log", 3, r#"{"timestamp":120,"level":"FATAL"}"#);
        store.append_line("after.log", 4, r#"{"timestamp":121,"level":"CRITICAL"}"#);
        store.append_line(
            "invalid-time.log",
            5,
            r#"{"timestamp":"not-a-timestamp","level":"ERROR"}"#,
        );
        store.append_line("info.log", 6, r#"{"timestamp":60,"level":"INFO"}"#);

        let filter = ErrorPeaksFilter {
            from: Some(60.0),
            to: Some(120.0),
            ..ErrorPeaksFilter::default()
        };
        let peaks = build_error_peaks_with_filter(&store.entries, &filter);

        assert_eq!(
            ErrorPeaksFilter::default().granularity,
            ErrorPeakGranularity::OneMinute
        );
        assert_eq!(peaks.granularity, ErrorPeakGranularity::OneMinute);
        assert_eq!(
            peaks.stats_basis,
            ErrorPeakStatsBasis::ParsedErrorLevelEntries
        );
        assert_eq!(peaks.total_error_count, 3);
        assert_eq!(peaks.timestamped_error_count, 2);
        assert_eq!(peaks.untimestamped_error_count, 1);
        assert_eq!(peaks.peaks.len(), 2);
        assert_eq!(peaks.peaks[0].bucket_start, 60.0);
        assert_eq!(peaks.peaks[1].bucket_start, 120.0);
    }

    #[test]
    fn representative_record_uses_earliest_timestamp_then_input_order() {
        let mut store = LogStore::new();
        store.append_line(
            "late.log",
            7,
            r#"{"timestamp":50,"level":"ERROR","message":"late input, later time"}"#,
        );
        store.append_line(
            "earliest.log",
            8,
            r#"{"timestamp":10,"level":"ERROR","message":"first at earliest time"}"#,
        );
        store.append_line(
            "tied.log",
            9,
            r#"{"timestamp":10,"level":"ERROR","message":"second at earliest time"}"#,
        );

        let peaks = build_error_peaks(&store.entries, ErrorPeakGranularity::OneMinute);

        assert_eq!(peaks.peaks.len(), 1);
        assert_eq!(peaks.peaks[0].first_source, "earliest.log");
        assert_eq!(peaks.peaks[0].first_line_number, 8);
        assert_eq!(
            peaks.peaks[0].representative_raw,
            r#"{"timestamp":10,"level":"ERROR","message":"first at earliest time"}"#
        );
    }
}
