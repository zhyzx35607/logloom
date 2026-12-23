//! Timestamp parsing, inclusive time filtering, and compact timeline summaries.

use crate::LogEntry;
use serde::Serialize;

const SECONDS_PER_DAY: f64 = 86_400.0;

/// A time interval on the log timeline. `start` and `end` are Unix seconds.
#[derive(Clone, Debug, Serialize)]
pub struct TimeBucket {
    pub index: usize,
    pub start: f64,
    pub end: f64,
    pub count: usize,
    pub errors: usize,
    pub first_id: Option<usize>,
    pub last_id: Option<usize>,
    pub first_error_id: Option<usize>,
    pub last_error_id: Option<usize>,
}

/// Parse an ISO-like timestamp or a Unix timestamp into seconds.
///
/// Supported ISO forms are `YYYY-MM-DD`, `YYYY-MM-DD HH:MM`, `YYYY-MM-DD HH:MM:SS`, and
/// `YYYY-MM-DDTHH:MM:SS[.fraction][Z|±HH:MM]`. Numeric timestamps in seconds,
/// milliseconds, microseconds, and nanoseconds are accepted. Returned timestamps use `f64`,
/// so sub-microsecond input precision may be rounded.
pub fn parse_timestamp(value: &str) -> Option<f64> {
    if let Ok(mut timestamp) = value.parse::<f64>() {
        if !timestamp.is_finite() {
            return None;
        }
        let magnitude = timestamp.abs();
        if magnitude >= 100_000_000_000_000_000.0 {
            timestamp /= 1_000_000_000.0;
        } else if magnitude >= 100_000_000_000_000.0 {
            timestamp /= 1_000_000.0;
        } else if magnitude >= 100_000_000_000.0 {
            timestamp /= 1_000.0;
        }
        return Some(timestamp);
    }

    if !value.is_ascii() {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes.len() < 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }

    let year = parse_timestamp_component(value.get(0..4)?)?;
    let month = parse_timestamp_component(value.get(5..7)?)?;
    let day = parse_timestamp_component(value.get(8..10)?)?;
    if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
        return None;
    }

    let mut seconds_in_day = 0.0;
    let mut offset_seconds = 0.0;
    let mut avoid_rounding_up_to_next_second = false;
    if bytes.len() > 10 {
        if !matches!(bytes.get(10), Some(b'T' | b't' | b' ')) {
            return None;
        }
        if bytes.get(13) != Some(&b':') {
            return None;
        }
        let hour = parse_timestamp_component(value.get(11..13)?)?;
        let minute = parse_timestamp_component(value.get(14..16)?)?;
        if hour > 23 || minute > 59 {
            return None;
        }

        if bytes.len() == 16 {
            seconds_in_day = (hour * 3600 + minute * 60) as f64;
            return Some(
                days_since_epoch(year, month, day) as f64 * SECONDS_PER_DAY + seconds_in_day,
            );
        }
        if bytes.len() < 19 || bytes.get(16) != Some(&b':') {
            return None;
        }
        let second = parse_timestamp_component(value.get(17..19)?)?;
        if second > 60 {
            return None;
        }

        let mut suffix_start = 19;
        let fraction = if bytes.get(19) == Some(&b'.') {
            suffix_start = 20;
            while bytes.get(suffix_start).is_some_and(u8::is_ascii_digit) {
                suffix_start += 1;
            }
            if suffix_start == 20 {
                return None;
            }
            let fraction = value.get(19..suffix_start)?.parse::<f64>().ok()?;
            avoid_rounding_up_to_next_second = second < 60 && fraction >= 0.5;
            fraction
        } else {
            0.0
        };
        seconds_in_day = (hour * 3600 + minute * 60 + second) as f64 + fraction;

        let suffix = value.get(suffix_start..)?;
        if suffix.eq_ignore_ascii_case("z") || suffix.is_empty() {
            offset_seconds = 0.0;
        } else if suffix.len() == 6
            && matches!(suffix.as_bytes().first(), Some(b'+' | b'-'))
            && suffix.as_bytes().get(3) == Some(&b':')
        {
            let sign = if suffix.starts_with('+') { 1.0 } else { -1.0 };
            let hours = parse_timestamp_component(suffix.get(1..3)?)?;
            let minutes = parse_timestamp_component(suffix.get(4..6)?)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            offset_seconds = sign * (hours * 3600 + minutes * 60) as f64;
        } else {
            return None;
        }
    }

    let timestamp = days_since_epoch(year, month, day) as f64 * SECONDS_PER_DAY + seconds_in_day
        - offset_seconds;
    if avoid_rounding_up_to_next_second && timestamp.fract() == 0.0 {
        Some(next_down(timestamp))
    } else {
        Some(timestamp)
    }
}

/// Return whether a timestamp is at or after an inclusive lower bound.
pub fn at_or_after(timestamp: &str, from: &str) -> bool {
    match (parse_timestamp(timestamp), parse_timestamp(from)) {
        (Some(timestamp), Some(from)) => timestamp >= from,
        _ => false,
    }
}

/// Return whether a timestamp is at or before an inclusive upper bound.
/// A date-only upper bound includes the whole calendar day.
pub fn at_or_before(timestamp: &str, to: &str) -> bool {
    let (Some(timestamp), Some(bound)) = (parse_timestamp(timestamp), parse_timestamp(to)) else {
        return false;
    };
    if is_date_only(to) {
        timestamp < bound + SECONDS_PER_DAY
    } else if is_minute_precision(to) {
        timestamp < bound + 60.0
    } else {
        timestamp <= bound
    }
}

/// Parse an inclusive upper bound as the greatest representable timestamp within it.
///
/// Date-only bounds include the full day, and minute-precision bounds include the full minute.
pub fn inclusive_timestamp_upper_bound(value: &str) -> Option<f64> {
    let bound = parse_timestamp(value)?;
    Some(if is_date_only(value) {
        next_down(bound + SECONDS_PER_DAY)
    } else if is_minute_precision(value) {
        next_down(bound + 60.0)
    } else {
        bound
    })
}

/// Divide timestamped entries into chronological intervals for a UI overview.
/// Untimestamped or unsupported timestamp entries are omitted from the buckets.
pub fn timeline_buckets(entries: &[LogEntry], bucket_count: usize) -> Vec<TimeBucket> {
    let timestamped = entries
        .iter()
        .filter_map(|entry| {
            entry
                .timestamp
                .as_deref()
                .and_then(parse_timestamp)
                .map(|time| (entry, time))
        })
        .collect::<Vec<_>>();
    let Some(minimum) = timestamped
        .iter()
        .map(|(_, timestamp)| *timestamp)
        .reduce(f64::min)
    else {
        return Vec::new();
    };
    let maximum = timestamped
        .iter()
        .map(|(_, timestamp)| *timestamp)
        .reduce(f64::max)
        .unwrap_or(minimum);
    let span = maximum - minimum;
    let count = if span == 0.0 { 1 } else { bucket_count.max(1) };
    let width = if span == 0.0 {
        0.0
    } else {
        span / count as f64
    };
    let mut buckets = (0..count)
        .map(|index| TimeBucket {
            index,
            start: minimum + width * index as f64,
            end: if index + 1 == count {
                maximum
            } else {
                minimum + width * (index + 1) as f64
            },
            count: 0,
            errors: 0,
            first_id: None,
            last_id: None,
            first_error_id: None,
            last_error_id: None,
        })
        .collect::<Vec<_>>();

    for (entry, timestamp) in timestamped {
        let index = if width == 0.0 {
            0
        } else {
            (((timestamp - minimum) / width).floor() as usize).min(count - 1)
        };
        let bucket = &mut buckets[index];
        bucket.count += 1;
        bucket.first_id.get_or_insert(entry.id);
        bucket.last_id = Some(entry.id);
        if is_error(entry) {
            bucket.errors += 1;
            bucket.first_error_id.get_or_insert(entry.id);
            bucket.last_error_id = Some(entry.id);
        }
    }
    buckets
}

fn parse_timestamp_component(value: &str) -> Option<i64> {
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

fn next_down(value: f64) -> f64 {
    if value.is_nan() || value == f64::NEG_INFINITY {
        value
    } else if value == 0.0 {
        -f64::from_bits(1)
    } else if value > 0.0 {
        f64::from_bits(value.to_bits() - 1)
    } else {
        f64::from_bits(value.to_bits() + 1)
    }
}

fn is_date_only(value: &str) -> bool {
    value.len() == 10
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
}

fn is_minute_precision(value: &str) -> bool {
    value.len() == 16
        && value.as_bytes().get(4) == Some(&b'-')
        && value.as_bytes().get(7) == Some(&b'-')
        && matches!(value.as_bytes().get(10), Some(b'T' | b't' | b' '))
        && value.as_bytes().get(13) == Some(&b':')
}

fn is_error(entry: &LogEntry) -> bool {
    let level_is_error = entry.level.as_deref().is_some_and(|level| {
        matches!(
            level.to_ascii_uppercase().as_str(),
            "ERROR" | "FATAL" | "CRITICAL"
        )
    });
    let text =
        format!("{} {}", entry.level.as_deref().unwrap_or(""), entry.raw).to_ascii_lowercase();
    level_is_error
        || ["panic", "fatal", "error", "exception", "failed", "failure"]
            .iter()
            .any(|keyword| text.contains(keyword))
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap_year(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn is_leap_year(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_since_epoch(year: i64, month: i64, day: i64) -> i64 {
    let adjusted_year = year - i64::from(month <= 2);
    let era = if adjusted_year >= 0 {
        adjusted_year
    } else {
        adjusted_year - 399
    } / 400;
    let year_of_era = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let day_of_year = (153 * adjusted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::{
        at_or_after, at_or_before, inclusive_timestamp_upper_bound, parse_timestamp,
        timeline_buckets,
    };
    use crate::{build_volume_timeline, LogStore, SearchFilter, VolumeTimelineGranularity};

    #[test]
    fn parses_iso_offsets_and_epoch_units() {
        assert_eq!(
            parse_timestamp("2024-01-01T01:00:00+01:00"),
            parse_timestamp("2024-01-01T00:00:00Z")
        );
        assert_eq!(parse_timestamp("1704067200000"), Some(1_704_067_200.0));
        assert_eq!(parse_timestamp("1704067200000000"), Some(1_704_067_200.0));
        assert_eq!(
            parse_timestamp("1704067200000000000"),
            Some(1_704_067_200.0)
        );
        assert_eq!(parse_timestamp("1704067200"), Some(1_704_067_200.0));
        assert_eq!(
            parse_timestamp("2023-12-31T19:00:00-05:00"),
            Some(1_704_067_200.0)
        );
        assert_eq!(parse_timestamp("2024-02-30T00:00:00Z"), None);
    }

    #[test]
    fn rejects_non_finite_timestamps_and_signed_iso_components() {
        for timestamp in [
            "NaN",
            "inf",
            "-inf",
            "Infinity",
            "1e309",
            "-1e309",
            "+024-01-01T00:00:00Z",
            "2024-+1-01T00:00:00Z",
            "2024-01-+1T00:00:00Z",
            "2024-01-01T-1:00:00Z",
            "2024-01-01T00:-1:00Z",
            "2024-01-01T00:00:-1Z",
            "2024-01-01T+1:00:00Z",
            "2024-01-01T00:+1:00Z",
            "2024-01-01T00:00:+1Z",
            "2024-01-01T00:00:00+-1:00",
            "2024-01-01T00:00:00+00:-1",
            "2024-01-01T00:00:00++1:00",
            "2024-01-01T00:00:00+00:+1",
        ] {
            assert_eq!(parse_timestamp(timestamp), None, "{timestamp}");
        }
    }

    #[test]
    fn date_bounds_include_the_full_day_and_timestamp_edges() {
        assert!(at_or_after("2024-02-29T00:00:00Z", "2024-02-29"));
        assert!(at_or_before("2024-02-29T23:59:59.999Z", "2024-02-29"));
        assert!(!at_or_before("2024-03-01T00:00:00Z", "2024-02-29"));
        assert!(at_or_before("2024-02-29T10:00:00Z", "2024-02-29T10:00:00Z"));
        assert!(at_or_before("2024-02-29T10:00:59Z", "2024-02-29T10:00"));
        assert!(!at_or_before("2024-02-29T10:01:00Z", "2024-02-29T10:00"));
    }

    #[test]
    fn inclusive_upper_bound_preserves_date_minute_and_exact_timestamp_precision() {
        let day_start = parse_timestamp("2024-02-29").unwrap();
        let day_end = day_start + 86_400.0;
        let day_upper_bound = inclusive_timestamp_upper_bound("2024-02-29").unwrap();
        assert_eq!(day_upper_bound, f64::from_bits(day_end.to_bits() - 1));
        assert!(parse_timestamp("2024-02-29T23:59:59.999Z").unwrap() <= day_upper_bound);
        assert!(parse_timestamp("2024-03-01T00:00:00Z").unwrap() > day_upper_bound);

        let minute_start = parse_timestamp("2024-02-29T10:00").unwrap();
        let minute_end = minute_start + 60.0;
        let minute_upper_bound = inclusive_timestamp_upper_bound("2024-02-29T10:00").unwrap();
        assert_eq!(minute_upper_bound, f64::from_bits(minute_end.to_bits() - 1));
        assert!(parse_timestamp("2024-02-29T10:00:59.999Z").unwrap() <= minute_upper_bound);
        assert!(parse_timestamp("2024-02-29T10:01:00Z").unwrap() > minute_upper_bound);

        let exact_timestamp = "2024-02-29T10:00:30Z";
        assert_eq!(
            inclusive_timestamp_upper_bound(exact_timestamp),
            parse_timestamp(exact_timestamp)
        );
    }

    #[test]
    fn timeline_buckets_count_errors_and_keep_log_ids() {
        let mut store = LogStore::new();
        store.append_line("app.log", 1, "2024-01-01T00:00:00Z INFO ready");
        store.append_line("app.log", 2, "2024-01-01T00:00:01Z ERROR failed");
        store.append_line("app.log", 3, "untimestamped line");
        let buckets = timeline_buckets(&store.entries, 2);

        assert_eq!(buckets.len(), 2);
        assert_eq!(buckets[0].count, 1);
        assert_eq!(buckets[1].errors, 1);
        assert_eq!(buckets[1].first_error_id, Some(1));
        assert_eq!(buckets[1].last_error_id, Some(1));
    }

    #[test]
    fn timeline_uses_one_bucket_when_all_timestamps_match() {
        let mut store = LogStore::new();
        store.append_line("app.log", 1, "2024-01-01T00:00:00Z INFO ready");
        store.append_line("app.log", 2, "2024-01-01T00:00:00Z ERROR failed");

        let buckets = timeline_buckets(&store.entries, 12);

        assert_eq!(buckets.len(), 1);
        assert_eq!(buckets[0].count, 2);
        assert_eq!(buckets[0].errors, 1);
    }

    #[test]
    fn volume_timeline_reports_invalid_timestamps_separately_from_bucket_totals() {
        let mut store = LogStore::new();
        store.append_line("app.log", 1, r#"{"timestamp":"10","message":"ok"}"#);
        store.append_line(
            "app.log",
            2,
            r#"{"timestamp":"not-a-time","level":"ERROR","message":"failed"}"#,
        );
        store.append_line("app.log", 3, "INFO no timestamp");
        store.append_line("app.log", 4, r#"{"timestamp":"NaN","message":"invalid"}"#);
        store.append_line("app.log", 5, r#"{"timestamp":"inf","message":"invalid"}"#);
        store.append_line(
            "app.log",
            6,
            r#"{"timestamp":"2024-01-01T-1:00:00Z","message":"invalid"}"#,
        );

        let summary = build_volume_timeline(&store.entries, VolumeTimelineGranularity::Minute);

        assert_eq!(summary.timestamped_count, 1);
        assert_eq!(summary.untimestamped_count, 5);
        assert_eq!(
            summary.timestamped_count + summary.untimestamped_count,
            store.entries.len()
        );
        assert_eq!(summary.untimestamped_ids, vec![1, 2, 3, 4, 5]);
        assert_eq!(
            summary
                .buckets
                .iter()
                .map(|bucket| bucket.count)
                .sum::<usize>(),
            1
        );
        assert_eq!(summary.buckets[0].errors, 0);
    }

    #[test]
    fn volume_timeline_uses_half_open_utc_edges_and_counts_each_error_record() {
        let mut store = LogStore::new();
        store.append_line(
            "app.log",
            1,
            r#"{"timestamp":"2024-01-01T00:00:59.999999999Z","message":"before boundary"}"#,
        );
        store.append_line(
            "app.log",
            2,
            r#"{"timestamp":"1704067260000","level":"ERROR","request_id":"same","message":"first"}"#,
        );
        store.append_line(
            "app.log",
            3,
            r#"{"timestamp":"2024-01-01T01:01:00+01:00","level":"ERROR","request_id":"same","message":"second"}"#,
        );
        store.append_line(
            "app.log",
            4,
            r#"{"timestamp":"1704067320000000000","message":"maximum at next boundary"}"#,
        );

        let summary = build_volume_timeline(&store.entries, VolumeTimelineGranularity::Minute);
        let buckets = &summary.buckets;

        assert_eq!(summary.timestamped_count, 4);
        assert_eq!(buckets.len(), 3);
        assert_eq!(
            (buckets[0].start, buckets[0].end),
            (1_704_067_200.0, 1_704_067_260.0)
        );
        assert_eq!(
            (buckets[1].start, buckets[1].end),
            (1_704_067_260.0, 1_704_067_320.0)
        );
        assert_eq!(
            (buckets[2].start, buckets[2].end),
            (1_704_067_320.0, 1_704_067_380.0)
        );
        assert_eq!(buckets[0].count, 1);
        assert_eq!(
            (buckets[0].first_id, buckets[0].last_id),
            (Some(0), Some(0))
        );
        assert_eq!(buckets[1].count, 2);
        assert_eq!(
            (buckets[1].first_id, buckets[1].last_id),
            (Some(1), Some(2))
        );
        assert_eq!(buckets[1].errors, 2);
        assert_eq!(
            (buckets[1].first_error_id, buckets[1].last_error_id),
            (Some(1), Some(2))
        );
        assert_eq!(buckets[2].count, 1);
        assert_eq!(buckets[2].first_id, Some(3));

        let before_boundary = store.search(&SearchFilter {
            from: Some(buckets[0].start.to_string()),
            to: Some(f64::from_bits(buckets[0].end.to_bits() - 1).to_string()),
            ..SearchFilter::default()
        });
        let inclusive_boundary = store.search(&SearchFilter {
            from: Some(buckets[0].start.to_string()),
            to: Some(buckets[0].end.to_string()),
            ..SearchFilter::default()
        });

        assert_eq!(before_boundary, vec![0]);
        assert_eq!(inclusive_boundary, vec![0, 1, 2]);
    }

    #[test]
    fn search_uses_minute_bounds_and_parses_plain_epoch_timestamps() {
        let mut store = LogStore::new();
        store.append_line("app.log", 1, "2024-01-01T10:00:59Z ERROR failure");
        store.append_line("app.log", 2, "2024-01-01T10:01:00Z INFO next minute");
        store.append_line("app.log", 3, "1704067200000 INFO epoch timestamp");
        store.append_line("app.log", 4, "INFO no timestamp");

        let minute = store.search(&SearchFilter {
            from: Some("2024-01-01T10:00".to_string()),
            to: Some("2024-01-01T10:00".to_string()),
            ..SearchFilter::default()
        });
        let date = store.search(&SearchFilter {
            from: Some("2024-01-01".to_string()),
            to: Some("2024-01-01".to_string()),
            ..SearchFilter::default()
        });

        assert_eq!(minute, vec![0]);
        assert_eq!(date, vec![0, 1, 2]);
    }

    #[test]
    fn search_excludes_json_entries_with_invalid_timestamps() {
        let mut store = LogStore::new();
        store.append_line(
            "app.jsonl",
            1,
            r#"{"timestamp":"2024-01-01T12:00:00X","message":"invalid time"}"#,
        );
        store.append_line(
            "app.jsonl",
            2,
            r#"{"timestamp":"2024-01-01T12:00:00Z","message":"valid time"}"#,
        );

        let results = store.search(&SearchFilter {
            from: Some("2024-01-01T00:00:00Z".to_string()),
            to: Some("2024-01-01T23:59:59Z".to_string()),
            ..SearchFilter::default()
        });

        assert_eq!(results, vec![1]);
    }

    #[test]
    fn search_parses_split_date_and_time_timestamps() {
        let mut store = LogStore::new();
        store.append_line("app.log", 1, "INFO 2024-01-01 10:00:59 request completed");
        store.append_line("app.log", 2, "INFO 2024-01-01 10:01:00 next minute");

        let results = store.search(&SearchFilter {
            from: Some("2024-01-01T10:00".to_string()),
            to: Some("2024-01-01T10:00".to_string()),
            ..SearchFilter::default()
        });

        assert_eq!(results, vec![0]);
    }
}
