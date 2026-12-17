use crate::error_groups::{error_group_report, filter_error_entries, ErrorGroupFilter};
use crate::time_navigation::parse_timestamp;
use crate::LogEntry;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorTrendFilter {
    pub window_seconds: u64,
    pub source: Option<String>,
    pub service: Option<String>,
    pub level: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub top: usize,
}

impl Default for ErrorTrendFilter {
    fn default() -> Self {
        Self {
            window_seconds: 0,
            source: None,
            service: None,
            level: None,
            from: None,
            to: None,
            top: 5,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorTrendBucket {
    pub bucket_start: f64,
    pub bucket_end: f64,
    pub first_timestamp: f64,
    pub last_timestamp: f64,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorTrendTopError {
    pub rank: usize,
    pub error_type: String,
    pub levels: Vec<String>,
    pub message: String,
    pub normalized_message: String,
    pub count: usize,
    pub first_source: String,
    pub first_line_number: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorTrendRecord {
    pub source: String,
    pub line_number: usize,
    pub raw: String,
    pub original_timestamp: Option<String>,
    pub level: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ErrorTrend {
    pub window_seconds: u64,
    pub input_count: usize,
    pub matched_count: usize,
    pub timestamped_count: usize,
    pub untimestamped_count: usize,
    pub peak_window: Option<ErrorTrendPeak>,
    pub buckets: Vec<ErrorTrendBucket>,
    pub top_errors: Vec<ErrorTrendTopError>,
    pub untimestamped_records: Vec<ErrorTrendRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorTrendPeak {
    pub bucket_start: f64,
    pub bucket_end: f64,
    pub count: usize,
}

pub fn build_error_trend(
    entries: &[LogEntry],
    filter: &ErrorTrendFilter,
) -> Result<ErrorTrend, String> {
    if filter.window_seconds == 0 {
        return Err("时间窗口必须大于 0".to_string());
    }

    let group_filter = ErrorGroupFilter {
        source: filter.source.clone(),
        service: filter.service.clone(),
        level: filter.level.clone(),
        from: filter.from.clone(),
        to: filter.to.clone(),
    };
    let report = error_group_report(entries, &group_filter);
    let filtered = filter_error_entries(entries, &group_filter);

    let mut bucket_entries = Vec::new();
    let mut untimestamped_records = Vec::new();
    for entry in filtered {
        let timestamp = entry
            .timestamp
            .as_deref()
            .and_then(parse_timestamp)
            .filter(|timestamp| timestamp.is_finite());
        if let Some(timestamp) = timestamp {
            let bucket_index = (timestamp / filter.window_seconds as f64).floor();
            bucket_entries.push((bucket_index, timestamp));
        } else {
            untimestamped_records.push(ErrorTrendRecord {
                source: entry.source,
                line_number: entry.line_number,
                raw: entry.raw,
                original_timestamp: entry.timestamp.or_else(|| {
                    ["timestamp", "@timestamp", "time", "ts"]
                        .iter()
                        .find_map(|candidate| {
                            entry
                                .fields
                                .iter()
                                .find(|(key, _)| key.eq_ignore_ascii_case(candidate))
                                .map(|(_, value)| value.clone())
                        })
                }),
                level: entry.level.unwrap_or_default().trim().to_ascii_uppercase(),
            });
        }
    }

    bucket_entries.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.total_cmp(&right.1))
    });
    let mut buckets = Vec::new();
    let mut index = 0;
    while index < bucket_entries.len() {
        let bucket_index = bucket_entries[index].0;
        let first_timestamp = bucket_entries[index].1;
        let mut last_timestamp = first_timestamp;
        let mut count = 0;
        while index < bucket_entries.len()
            && bucket_entries[index].0.total_cmp(&bucket_index).is_eq()
        {
            last_timestamp = bucket_entries[index].1;
            count += 1;
            index += 1;
        }
        let bucket_start = bucket_index * filter.window_seconds as f64;
        buckets.push(ErrorTrendBucket {
            bucket_start,
            bucket_end: bucket_start + filter.window_seconds as f64,
            first_timestamp,
            last_timestamp,
            count,
        });
    }

    let mut message_counts = BTreeMap::<String, ErrorTrendTopError>::new();
    for group in report.groups {
        let message_entry = message_counts
            .entry(group.normalized_message.clone())
            .or_insert_with(|| ErrorTrendTopError {
                rank: 0,
                error_type: group.error_type.clone(),
                levels: vec![group.level.clone()],
                message: group.message.clone(),
                normalized_message: group.normalized_message.clone(),
                count: 0,
                first_source: group.first_source.clone(),
                first_line_number: group.first_line_number,
            });
        message_entry.count += group.count;
        if !message_entry.levels.contains(&group.level) {
            message_entry.levels.push(group.level);
            message_entry.levels.sort();
        }
    }

    let mut top_errors = message_counts.into_values().collect::<Vec<_>>();
    top_errors.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.normalized_message.cmp(&right.normalized_message))
    });
    top_errors.truncate(filter.top);
    for (index, error) in top_errors.iter_mut().enumerate() {
        error.rank = index + 1;
    }

    let timestamped_count = buckets.iter().map(|bucket| bucket.count).sum();
    let untimestamped_count = untimestamped_records.len();
    let peak_window = buckets
        .iter()
        .max_by(|left, right| {
            left.count
                .cmp(&right.count)
                .then_with(|| right.bucket_start.total_cmp(&left.bucket_start))
        })
        .map(|bucket| ErrorTrendPeak {
            bucket_start: bucket.bucket_start,
            bucket_end: bucket.bucket_end,
            count: bucket.count,
        });
    Ok(ErrorTrend {
        window_seconds: filter.window_seconds,
        input_count: entries.len(),
        matched_count: report.total_entries,
        timestamped_count,
        untimestamped_count,
        peak_window,
        buckets,
        top_errors,
        untimestamped_records,
    })
}

#[cfg(test)]
mod tests {
    use super::{build_error_trend, ErrorTrendFilter};
    use crate::LogStore;

    #[test]
    fn builds_custom_epoch_buckets_and_ranks_normalized_errors() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2024-01-01T00:00:05Z","level":"ERROR","message":"TimeoutError: request_id=req-1 failed"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2024-01-01T00:00:10Z","level":"FATAL","message":"TimeoutError: request_id=req-2 failed"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2024-01-01T00:01:00Z","level":"CRITICAL","message":"ValueError: invalid input"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"timestamp":"2024-01-01T00:01:10Z","level":"WARN","message":"ignored"}"#,
        );

        let trend = build_error_trend(
            &store.entries,
            &ErrorTrendFilter {
                window_seconds: 60,
                ..ErrorTrendFilter::default()
            },
        )
        .unwrap();

        assert_eq!(trend.matched_count, 3);
        assert_eq!(trend.timestamped_count, 3);
        assert_eq!(trend.buckets.len(), 2);
        assert_eq!(trend.buckets[0].bucket_start, 1_704_067_200.0);
        assert_eq!(trend.buckets[0].count, 2);
        assert_eq!(trend.buckets[1].bucket_start, 1_704_067_260.0);
        let peak = trend.peak_window.as_ref().unwrap();
        assert_eq!(peak.bucket_start, 1_704_067_200.0);
        assert_eq!(peak.count, 2);
        assert_eq!(trend.top_errors[0].error_type, "TimeoutError");
        assert_eq!(trend.top_errors[0].count, 2);
        assert_eq!(trend.top_errors[0].levels, ["ERROR", "FATAL"]);
        assert_eq!(trend.top_errors[0].rank, 1);
        assert_eq!(trend.top_errors[0].first_source, "api.log");
        assert_eq!(trend.top_errors[0].first_line_number, 1);
    }

    #[test]
    fn applies_level_and_inclusive_time_bounds() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2024-01-01T00:00:59Z","level":"ERROR","message":"first"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2024-01-01T00:01:00Z","level":"FATAL","message":"included"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2024-01-01T00:01:01Z","level":"CRITICAL","message":"after bound"}"#,
        );

        let trend = build_error_trend(
            &store.entries,
            &ErrorTrendFilter {
                window_seconds: 60,
                level: Some("fatal".to_string()),
                from: Some("2024-01-01T00:01:00Z".to_string()),
                to: Some("2024-01-01T00:01:00Z".to_string()),
                ..ErrorTrendFilter::default()
            },
        )
        .unwrap();

        assert_eq!(trend.matched_count, 1);
        assert_eq!(trend.buckets[0].count, 1);
        assert_eq!(trend.top_errors[0].count, 1);
    }

    #[test]
    fn retains_unparseable_timestamp_text_and_source_location() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            7,
            r#"{"timestamp":"not-a-time","level":"ERROR","message":"invalid timestamp"}"#,
        );
        store.append_line(
            "worker.log",
            12,
            r#"{"level":"FATAL","message":"missing timestamp"}"#,
        );

        let trend = build_error_trend(
            &store.entries,
            &ErrorTrendFilter {
                window_seconds: 30,
                ..ErrorTrendFilter::default()
            },
        )
        .unwrap();

        assert_eq!(trend.matched_count, 2);
        assert_eq!(trend.timestamped_count, 0);
        assert_eq!(trend.untimestamped_count, 2);
        assert_eq!(trend.untimestamped_records[0].source, "api.log");
        assert_eq!(trend.untimestamped_records[0].line_number, 7);
        assert_eq!(
            trend.untimestamped_records[0].original_timestamp.as_deref(),
            Some("not-a-time")
        );
        assert!(trend.untimestamped_records[0]
            .raw
            .contains("invalid timestamp"));
        assert_eq!(trend.untimestamped_records[1].source, "worker.log");
        assert_eq!(trend.untimestamped_records[1].line_number, 12);
        assert_eq!(trend.untimestamped_records[1].original_timestamp, None);
    }

    #[test]
    fn handles_empty_results_and_rejects_zero_width() {
        let empty = build_error_trend(
            &[],
            &ErrorTrendFilter {
                window_seconds: 1,
                ..ErrorTrendFilter::default()
            },
        )
        .unwrap();
        assert_eq!(empty.matched_count, 0);
        assert!(empty.buckets.is_empty());
        assert!(empty.top_errors.is_empty());

        let no_matches = build_error_trend(&[], &ErrorTrendFilter::default()).unwrap_err();
        assert_eq!(no_matches, "时间窗口必须大于 0");
        assert_eq!(ErrorTrendFilter::default().top, 5);
    }
}
