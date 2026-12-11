//! Log-level totals and time buckets for the current source and time range.

use crate::time_navigation::{at_or_after, at_or_before, parse_timestamp};
use crate::LogEntry;
use serde::Serialize;
use std::collections::BTreeMap;

/// Summary of the entries matching the requested source and time bounds.
#[derive(Clone, Debug, Default, Serialize)]
pub struct LevelInsights {
    /// Number of matching entries, including entries without a recognized level.
    pub total: usize,
    /// Counts only entries with a parsed level; levels are normalized to uppercase.
    pub levels: Vec<LevelCount>,
    /// Non-empty chronological buckets, ranked by count (largest first).
    pub peaks: Vec<LevelPeak>,
}

/// Count and original id bounds for one normalized log level.
#[derive(Clone, Debug, Serialize)]
pub struct LevelCount {
    pub level: String,
    pub count: usize,
    pub first_id: usize,
    pub last_id: usize,
}

/// A time interval with a high log volume and ids that can be opened in the log list.
#[derive(Clone, Debug, Serialize)]
pub struct LevelPeak {
    pub index: usize,
    pub start: f64,
    pub end: f64,
    /// Whether this bucket includes its right boundary; all earlier buckets are half-open.
    pub end_inclusive: bool,
    /// Number of timestamped entries in this bucket.
    pub count: usize,
    /// Per-level counts in the bucket. Entries without a parsed level are omitted.
    pub levels: BTreeMap<String, usize>,
    /// First original log id for each recognized level in the bucket.
    pub level_first_ids: BTreeMap<String, usize>,
    pub first_id: usize,
    pub last_id: usize,
    /// Most common parsed level, or `UNKNOWN` if the bucket has no parsed levels.
    pub peak_level: String,
}

#[derive(Default)]
struct Bucket {
    start: f64,
    end: f64,
    count: usize,
    levels: BTreeMap<String, usize>,
    level_first_ids: BTreeMap<String, usize>,
    first_id: Option<usize>,
    last_id: Option<usize>,
}

/// Summarize entries for a source and inclusive time bounds.
///
/// Untimestamped entries remain part of the total and level counts when no time bound is set,
/// matching ordinary log search behavior. They cannot be assigned to a time bucket. Entries
/// without a parsed level contribute to `total` and bucket volume, but do not appear under a
/// synthetic `UNKNOWN` level so that every clickable level count maps to a real level filter.
pub fn level_insights(
    entries: &[LogEntry],
    source: Option<&str>,
    from: Option<&str>,
    to: Option<&str>,
    bucket_count: usize,
) -> LevelInsights {
    let matching = entries
        .iter()
        .filter(|entry| source.is_none_or(|source| entry.source == source))
        .filter(|entry| {
            if let Some(from) = from {
                if !entry
                    .timestamp
                    .as_deref()
                    .is_some_and(|timestamp| at_or_after(timestamp, from))
                {
                    return false;
                }
            }
            if let Some(to) = to {
                if !entry
                    .timestamp
                    .as_deref()
                    .is_some_and(|timestamp| at_or_before(timestamp, to))
                {
                    return false;
                }
            }
            true
        })
        .collect::<Vec<_>>();

    let mut counts: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    for entry in &matching {
        if let Some(level) = &entry.level {
            let level = level.to_ascii_uppercase();
            let count = counts.entry(level).or_insert((0, entry.id, entry.id));
            count.0 += 1;
            count.2 = entry.id;
        }
    }
    let levels = counts
        .into_iter()
        .map(|(level, (count, first_id, last_id))| LevelCount {
            level,
            count,
            first_id,
            last_id,
        })
        .collect();

    let timestamped = matching
        .iter()
        .filter_map(|entry| {
            entry
                .timestamp
                .as_deref()
                .and_then(parse_timestamp)
                .map(|timestamp| (*entry, timestamp))
        })
        .collect::<Vec<_>>();
    let peaks = if let Some(minimum) = timestamped
        .iter()
        .map(|(_, timestamp)| *timestamp)
        .reduce(f64::min)
    {
        let maximum = timestamped
            .iter()
            .map(|(_, timestamp)| *timestamp)
            .reduce(f64::max)
            .unwrap_or(minimum);
        let bucket_count = if maximum == minimum {
            1
        } else {
            bucket_count.max(1)
        };
        let width = (maximum - minimum) / bucket_count as f64;
        let mut buckets = (0..bucket_count)
            .map(|index| Bucket {
                start: minimum + width * index as f64,
                end: if index + 1 == bucket_count {
                    maximum
                } else {
                    minimum + width * (index + 1) as f64
                },
                ..Bucket::default()
            })
            .collect::<Vec<_>>();

        for (entry, timestamp) in timestamped {
            let index = if width == 0.0 {
                0
            } else {
                (((timestamp - minimum) / width).floor() as usize).min(bucket_count - 1)
            };
            let bucket = &mut buckets[index];
            bucket.count += 1;
            bucket.first_id.get_or_insert(entry.id);
            bucket.last_id = Some(entry.id);
            if let Some(level) = &entry.level {
                let level = level.to_ascii_uppercase();
                *bucket.levels.entry(level.clone()).or_insert(0) += 1;
                bucket.level_first_ids.entry(level).or_insert(entry.id);
            }
        }

        let mut peaks = buckets
            .into_iter()
            .enumerate()
            .filter_map(|(index, bucket)| {
                let first_id = bucket.first_id?;
                let last_id = bucket.last_id?;
                let peak_level = bucket
                    .levels
                    .iter()
                    .max_by(|(left_level, left_count), (right_level, right_count)| {
                        left_count
                            .cmp(right_count)
                            .then_with(|| left_level.cmp(right_level))
                    })
                    .map_or_else(|| "UNKNOWN".to_string(), |(level, _)| level.clone());
                Some(LevelPeak {
                    index,
                    start: bucket.start,
                    end: bucket.end,
                    end_inclusive: index + 1 == bucket_count,
                    count: bucket.count,
                    levels: bucket.levels,
                    level_first_ids: bucket.level_first_ids,
                    first_id,
                    last_id,
                    peak_level,
                })
            })
            .collect::<Vec<_>>();
        peaks.sort_by(|left, right| {
            right
                .count
                .cmp(&left.count)
                .then_with(|| left.index.cmp(&right.index))
        });
        peaks
    } else {
        Vec::new()
    };

    LevelInsights {
        total: matching.len(),
        levels,
        peaks,
    }
}

#[cfg(test)]
mod tests {
    use super::level_insights;
    use crate::LogStore;

    fn logs() -> LogStore {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"10","level":"debug","msg":"parsed"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"10","level":"ERROR","msg":"failure"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"90","level":"error","msg":"retry failed"}"#,
        );
        store.append_line(
            "worker.log",
            1,
            r#"{"timestamp":"50","level":"INFO","msg":"working"}"#,
        );
        store.append_line("api.log", 4, "ordinary line without timestamp");
        store
    }

    #[test]
    fn counts_normalized_levels_for_the_selected_source() {
        let store = logs();
        let summary = level_insights(&store.entries, Some("api.log"), None, None, 4);

        assert_eq!(summary.total, 4);
        assert_eq!(
            summary
                .levels
                .iter()
                .map(|count| (count.level.as_str(), count.count))
                .collect::<Vec<_>>(),
            [("DEBUG", 1), ("ERROR", 2)]
        );
        assert_eq!(
            summary
                .peaks
                .iter()
                .map(|bucket| bucket.count)
                .sum::<usize>(),
            3
        );
    }

    #[test]
    fn applies_inclusive_time_bounds_and_keeps_peak_ids_navigable() {
        let store = logs();
        let summary = level_insights(&store.entries, Some("api.log"), Some("10"), Some("90"), 2);

        assert_eq!(summary.total, 3);
        assert_eq!(summary.peaks.len(), 2);
        assert_eq!(summary.peaks[0].count, 2);
        assert_eq!(summary.peaks[0].first_id, 0);
        assert_eq!(summary.peaks[0].last_id, 1);
        assert_eq!(summary.peaks[0].peak_level, "ERROR");
        assert_eq!(summary.peaks[0].level_first_ids["ERROR"], 1);
        assert!(!summary.peaks[0].end_inclusive);
        assert_eq!(summary.peaks[1].first_id, 2);
        assert_eq!(summary.peaks[1].last_id, 2);
        assert_eq!(summary.peaks[1].level_first_ids["ERROR"], 2);
        assert!(summary.peaks[1].end_inclusive);
    }
}
