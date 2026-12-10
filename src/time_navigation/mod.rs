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
/// milliseconds, microseconds, and nanoseconds are accepted.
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

    let year = value.get(0..4)?.parse::<i64>().ok()?;
    let month = value.get(5..7)?.parse::<i64>().ok()?;
    let day = value.get(8..10)?.parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || !(1..=days_in_month(year, month)).contains(&day) {
        return None;
    }

    let mut seconds_in_day = 0.0;
    let mut offset_seconds = 0.0;
    if bytes.len() > 10 {
        if !matches!(bytes.get(10), Some(b'T' | b't' | b' ')) {
            return None;
        }
        if bytes.get(13) != Some(&b':') {
            return None;
        }
        let hour = value.get(11..13)?.parse::<i64>().ok()?;
        let minute = value.get(14..16)?.parse::<i64>().ok()?;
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
        let second = value.get(17..19)?.parse::<i64>().ok()?;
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
            value.get(19..suffix_start)?.parse::<f64>().ok()?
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
            let hours = suffix.get(1..3)?.parse::<i64>().ok()?;
            let minutes = suffix.get(4..6)?.parse::<i64>().ok()?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            offset_seconds = sign * (hours * 3600 + minutes * 60) as f64;
        } else {
            return None;
        }
    }

    Some(
        days_since_epoch(year, month, day) as f64 * SECONDS_PER_DAY + seconds_in_day
            - offset_seconds,
    )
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

/// Divide timestamped entries into chronological intervals for a UI overview.
/// Untimestamped or unsupported timestamp entries are ignored.
pub fn timeline_buckets(entries: &[LogEntry], bucket_count: usize) -> Vec<TimeBucket> {
    let timestamped = entries
        .iter()
        .filter_map(|entry| {
            entry
                .timestamp
                .as_deref()
                .and_then(parse_timestamp)
                .map(|timestamp| (entry, timestamp))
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
    use super::{at_or_after, at_or_before, parse_timestamp, timeline_buckets};
    use crate::{LogStore, SearchFilter};

    #[test]
    fn parses_iso_offsets_and_epoch_units() {
        assert_eq!(
            parse_timestamp("2024-01-01T01:00:00+01:00"),
            parse_timestamp("2024-01-01T00:00:00Z")
        );
        assert_eq!(parse_timestamp("1704067200000"), Some(1_704_067_200.0));
        assert_eq!(parse_timestamp("2024-02-30T00:00:00Z"), None);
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
