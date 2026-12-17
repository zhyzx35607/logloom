//! Fixed-width, epoch-aligned aggregation of timestamped log entries.

use crate::log_bookmarks::Bookmark;
use crate::time_navigation::{at_or_after, at_or_before, parse_timestamp};
use crate::LogEntry;
use serde::Serialize;
use std::collections::BTreeMap;

/// Search and time constraints used to build an event timeline.
#[derive(Clone, Debug, Default, Serialize)]
pub struct EventTimelineFilter {
    pub window_seconds: u64,
    pub query: String,
    pub level: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// A log line represented in a timeline event.
#[derive(Clone, Debug, Serialize)]
pub struct EventTimelineHit {
    pub source: String,
    pub line_number: usize,
    pub raw: String,
    pub timestamp: Option<String>,
    pub level: Option<String>,
    pub bookmarked: bool,
}

/// A set of matching log entries that share one epoch-aligned time bucket.
#[derive(Clone, Debug, Serialize)]
pub struct EventTimelineEvent {
    pub bucket_start: f64,
    pub bucket_end: f64,
    pub first_time: String,
    pub last_time: String,
    pub hit_count: usize,
    pub source_counts: BTreeMap<String, usize>,
    pub representative_hit: EventTimelineHit,
    pub bookmarked_hits: Vec<EventTimelineHit>,
}

/// Timeline output suitable for JSON serialization or Markdown rendering.
#[derive(Clone, Debug, Default, Serialize)]
pub struct EventTimeline {
    pub window_seconds: u64,
    pub matched_count: usize,
    pub untimestamped_hit_count: usize,
    pub untimestamped_source_counts: BTreeMap<String, usize>,
    pub untimestamped_representative_hits: Vec<EventTimelineHit>,
    pub untimestamped_bookmarked_hits: Vec<EventTimelineHit>,
    pub events: Vec<EventTimelineEvent>,
}

#[derive(Clone)]
struct TimedEntry<'a> {
    entry: &'a LogEntry,
    timestamp: f64,
    timestamp_text: &'a str,
}

struct EventBuilder<'a> {
    bucket_index: i64,
    first: TimedEntry<'a>,
    last: TimedEntry<'a>,
    representative: TimedEntry<'a>,
    hits: usize,
    source_counts: BTreeMap<String, usize>,
    bookmarked_entries: Vec<TimedEntry<'a>>,
}

#[derive(Default)]
struct UntimestampedBuilder<'a> {
    hits: usize,
    source_counts: BTreeMap<String, usize>,
    representatives: BTreeMap<String, &'a LogEntry>,
    bookmarked_representatives: BTreeMap<String, &'a LogEntry>,
    bookmarked_entries: Vec<&'a LogEntry>,
}

/// Parse an integer window expressed in seconds, minutes, hours, or days.
///
/// Bare numbers are interpreted as seconds. Examples include `30s`, `5m`,
/// `2 hours`, `1小时`, and `3days`.
pub fn parse_window_seconds(value: &str) -> Result<u64, String> {
    let value = value.trim();
    let digit_count = value.chars().take_while(char::is_ascii_digit).count();
    if digit_count == 0 {
        return Err(format!("无效的时间窗口：{value}"));
    }
    let amount = value[..digit_count]
        .parse::<u64>()
        .map_err(|_| format!("时间窗口超出范围：{value}"))?;
    if amount == 0 {
        return Err("时间窗口必须大于 0".to_string());
    }
    let unit = value[digit_count..].trim().to_ascii_lowercase();
    let multiplier = match unit.as_str() {
        "" | "s" | "sec" | "secs" | "second" | "seconds" | "秒" => 1,
        "m" | "min" | "mins" | "minute" | "minutes" | "分" | "分钟" => 60,
        "h" | "hr" | "hrs" | "hour" | "hours" | "时" | "小时" => 3_600,
        "d" | "day" | "days" | "天" => 86_400,
        _ => return Err(format!("不支持的时间窗口单位：{unit}")),
    };
    amount
        .checked_mul(multiplier)
        .ok_or_else(|| format!("时间窗口超出范围：{value}"))
}

/// Filter entries, aggregate timestamped entries into fixed epoch buckets, and
/// report matching entries that cannot be assigned to a bucket separately.
/// Entries without a parseable timestamp are included only when neither `from`
/// nor `to` is set, because their time range cannot be determined. Bookmark
/// identity follows source and line number.
pub fn build_event_timeline(
    entries: &[LogEntry],
    bookmarks: &[Bookmark],
    filter: &EventTimelineFilter,
) -> Result<EventTimeline, String> {
    if filter.window_seconds == 0 {
        return Err("时间窗口必须大于 0".to_string());
    }

    let bookmarked = bookmarks
        .iter()
        .map(|bookmark| (bookmark.source.as_str(), bookmark.line_number))
        .collect::<std::collections::HashSet<_>>();
    let query_terms = filter
        .query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    let level_filter = filter.level.as_deref().map(str::to_lowercase);
    let mut buckets = BTreeMap::<i64, EventBuilder<'_>>::new();
    let mut untimestamped = UntimestampedBuilder::default();
    let mut matched_count = 0;

    for entry in entries {
        if level_filter.as_deref().is_some_and(|level| {
            !entry
                .level
                .as_deref()
                .is_some_and(|entry_level| entry_level.eq_ignore_ascii_case(level))
        }) {
            continue;
        }
        let searchable = format!("{} {}", entry.raw, entry.message).to_lowercase();
        if !query_terms
            .iter()
            .all(|term| searchable.contains(term.as_str()))
        {
            continue;
        }

        let timestamp_text = entry.timestamp.as_deref();
        let timestamp = timestamp_text.and_then(parse_timestamp);
        if let (Some(timestamp_text), Some(_)) = (timestamp_text, timestamp) {
            if filter
                .from
                .as_deref()
                .is_some_and(|from| !at_or_after(timestamp_text, from))
            {
                continue;
            }
            if filter
                .to
                .as_deref()
                .is_some_and(|to| !at_or_before(timestamp_text, to))
            {
                continue;
            }
        } else if filter.from.is_some() || filter.to.is_some() {
            continue;
        }

        matched_count += 1;
        let Some((timestamp_text, timestamp)) = timestamp_text.zip(timestamp) else {
            add_untimestamped_hit(&mut untimestamped, entry, &bookmarked);
            continue;
        };

        let bucket_index = (timestamp / filter.window_seconds as f64).floor();
        if !bucket_index.is_finite()
            || bucket_index < i64::MIN as f64
            || bucket_index >= i64::MAX as f64
        {
            add_untimestamped_hit(&mut untimestamped, entry, &bookmarked);
            continue;
        }
        let bucket_index = bucket_index as i64;
        let timed_entry = TimedEntry {
            entry,
            timestamp,
            timestamp_text,
        };
        let is_bookmarked = bookmarked.contains(&(entry.source.as_str(), entry.line_number));

        match buckets.entry(bucket_index) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                let mut source_counts = BTreeMap::new();
                source_counts.insert(entry.source.clone(), 1);
                slot.insert(EventBuilder {
                    bucket_index,
                    bookmarked_entries: if is_bookmarked {
                        vec![timed_entry.clone()]
                    } else {
                        Vec::new()
                    },
                    first: timed_entry.clone(),
                    last: timed_entry.clone(),
                    representative: timed_entry,
                    hits: 1,
                    source_counts,
                });
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                let bucket = slot.get_mut();
                if is_bookmarked {
                    bucket.bookmarked_entries.push(timed_entry.clone());
                }
                if compare_timed_entries(&timed_entry, &bucket.first).is_lt() {
                    bucket.first = timed_entry.clone();
                }
                if compare_timed_entries(&timed_entry, &bucket.last).is_gt() {
                    bucket.last = timed_entry.clone();
                }
                if compare_timed_entries(&timed_entry, &bucket.representative).is_lt() {
                    bucket.representative = timed_entry;
                }
                bucket.hits += 1;
                *bucket
                    .source_counts
                    .entry(entry.source.clone())
                    .or_insert(0) += 1;
            }
        }
    }

    let events = buckets
        .into_values()
        .map(|mut bucket| {
            let width = filter.window_seconds as f64;
            let representative_entry = bucket.representative.entry;
            bucket.bookmarked_entries.sort_by(compare_timed_entries);
            EventTimelineEvent {
                bucket_start: bucket.bucket_index as f64 * width,
                bucket_end: (bucket.bucket_index as f64 + 1.0) * width,
                first_time: bucket.first.timestamp_text.to_string(),
                last_time: bucket.last.timestamp_text.to_string(),
                hit_count: bucket.hits,
                source_counts: bucket.source_counts,
                representative_hit: EventTimelineHit {
                    source: representative_entry.source.clone(),
                    line_number: representative_entry.line_number,
                    raw: representative_entry.raw.clone(),
                    timestamp: Some(bucket.representative.timestamp_text.to_string()),
                    level: representative_entry.level.clone(),
                    bookmarked: bookmarked.contains(&(
                        representative_entry.source.as_str(),
                        representative_entry.line_number,
                    )),
                },
                bookmarked_hits: bucket
                    .bookmarked_entries
                    .into_iter()
                    .map(|hit| event_timeline_hit(hit.entry, true))
                    .collect(),
            }
        })
        .collect();

    let mut untimestamped_representative_hits = Vec::new();
    for (source, representative) in &untimestamped.representatives {
        let representative_bookmarked =
            bookmarked.contains(&(representative.source.as_str(), representative.line_number));
        untimestamped_representative_hits.push(event_timeline_hit(
            representative,
            representative_bookmarked,
        ));

        if let Some(bookmarked_representative) =
            untimestamped.bookmarked_representatives.get(source)
        {
            if !std::ptr::eq(*representative, *bookmarked_representative) {
                untimestamped_representative_hits
                    .push(event_timeline_hit(bookmarked_representative, true));
            }
        }
    }
    untimestamped.bookmarked_entries.sort_by(|left, right| {
        left.source
            .cmp(&right.source)
            .then_with(|| compare_untimestamped_entries(left, right))
    });
    let untimestamped_bookmarked_hits = untimestamped
        .bookmarked_entries
        .into_iter()
        .map(|entry| event_timeline_hit(entry, true))
        .collect();

    Ok(EventTimeline {
        window_seconds: filter.window_seconds,
        matched_count,
        untimestamped_hit_count: untimestamped.hits,
        untimestamped_source_counts: untimestamped.source_counts,
        untimestamped_representative_hits,
        untimestamped_bookmarked_hits,
        events,
    })
}

/// Render a compact Markdown table with one row per event bucket.
pub fn render_event_timeline_markdown(timeline: &EventTimeline) -> String {
    let mut markdown = format!(
        "# 事件时间线\n\n- 时间窗口：{} 秒\n- 匹配数量：{}\n\n",
        timeline.window_seconds, timeline.matched_count
    );
    if timeline.events.is_empty() && timeline.untimestamped_hit_count == 0 {
        markdown.push_str("没有带时间戳的事件符合筛选条件。\n");
        return markdown;
    }

    if !timeline.events.is_empty() {
        markdown.push_str(
            "| 时间桶（Unix 秒） | 最早时间 | 最晚时间 | 命中数 | 来源 | 代表日志 | 收藏日志 |\n",
        );
        markdown.push_str("|---:|---|---|---:|---|---|---|\n");
        for event in &timeline.events {
            let sources = event
                .source_counts
                .iter()
                .map(|(source, count)| format!("{} ({count})", markdown_cell(source)))
                .collect::<Vec<_>>()
                .join(", ");
            let hit = &event.representative_hit;
            let bookmarked_hits = event
                .bookmarked_hits
                .iter()
                .map(|hit| {
                    format!(
                        "{}:{} ★ `{}`",
                        markdown_cell(&hit.source),
                        hit.line_number,
                        markdown_cell(&hit.raw),
                    )
                })
                .collect::<Vec<_>>()
                .join("<br>");
            markdown.push_str(&format!(
                "| {}–{} | {} | {} | {} | {} | {}:{}{} `{}` | {} |\n",
                event.bucket_start as i64,
                event.bucket_end as i64,
                markdown_cell(&event.first_time),
                markdown_cell(&event.last_time),
                event.hit_count,
                sources,
                markdown_cell(&hit.source),
                hit.line_number,
                if hit.bookmarked { " ★" } else { "" },
                markdown_cell(&hit.raw),
                bookmarked_hits,
            ));
        }
    } else {
        markdown.push_str("没有带时间戳的事件符合筛选条件。\n");
    }

    if timeline.untimestamped_hit_count > 0 {
        markdown.push_str(&format!(
            "\n## 无时间或无法分桶的命中\n\n- 命中数：{}\n- 来源：{}\n\n",
            timeline.untimestamped_hit_count,
            timeline
                .untimestamped_source_counts
                .iter()
                .map(|(source, count)| format!("{} ({count})", markdown_cell(source)))
                .collect::<Vec<_>>()
                .join(", "),
        ));
        markdown.push_str("| 来源 | 行号 | 收藏 | 代表日志 |\n");
        markdown.push_str("|---|---:|---|---|\n");
        for hit in &timeline.untimestamped_representative_hits {
            markdown.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                markdown_cell(&hit.source),
                hit.line_number,
                if hit.bookmarked { "★" } else { "" },
                markdown_cell(&hit.raw),
            ));
        }
        if !timeline.untimestamped_bookmarked_hits.is_empty() {
            markdown.push_str("\n### 收藏命中\n\n| 来源 | 行号 | 收藏 | 日志 |\n");
            markdown.push_str("|---|---:|---|---|\n");
            for hit in &timeline.untimestamped_bookmarked_hits {
                markdown.push_str(&format!(
                    "| {} | {} | ★ | {} |\n",
                    markdown_cell(&hit.source),
                    hit.line_number,
                    markdown_cell(&hit.raw),
                ));
            }
        }
    }
    markdown
}

fn add_untimestamped_hit<'a>(
    builder: &mut UntimestampedBuilder<'a>,
    entry: &'a LogEntry,
    bookmarked: &std::collections::HashSet<(&str, usize)>,
) {
    builder.hits += 1;
    *builder
        .source_counts
        .entry(entry.source.clone())
        .or_insert(0) += 1;
    builder
        .representatives
        .entry(entry.source.clone())
        .and_modify(|representative| {
            if compare_untimestamped_entries(entry, representative).is_lt() {
                *representative = entry;
            }
        })
        .or_insert(entry);

    if bookmarked.contains(&(entry.source.as_str(), entry.line_number)) {
        builder.bookmarked_entries.push(entry);
        builder
            .bookmarked_representatives
            .entry(entry.source.clone())
            .and_modify(|representative| {
                if compare_untimestamped_entries(entry, representative).is_lt() {
                    *representative = entry;
                }
            })
            .or_insert(entry);
    }
}

fn compare_untimestamped_entries(left: &LogEntry, right: &LogEntry) -> std::cmp::Ordering {
    left.line_number
        .cmp(&right.line_number)
        .then_with(|| left.raw.cmp(&right.raw))
        .then_with(|| left.timestamp.cmp(&right.timestamp))
}

fn event_timeline_hit(entry: &LogEntry, bookmarked: bool) -> EventTimelineHit {
    let timestamp = entry
        .timestamp
        .as_deref()
        .and_then(|timestamp| parse_timestamp(timestamp).map(|_| timestamp.to_string()));
    EventTimelineHit {
        source: entry.source.clone(),
        line_number: entry.line_number,
        raw: entry.raw.clone(),
        timestamp,
        level: entry.level.clone(),
        bookmarked,
    }
}

fn compare_timed_entries(left: &TimedEntry<'_>, right: &TimedEntry<'_>) -> std::cmp::Ordering {
    left.timestamp
        .total_cmp(&right.timestamp)
        .then_with(|| left.entry.source.cmp(&right.entry.source))
        .then_with(|| left.entry.line_number.cmp(&right.entry.line_number))
        .then_with(|| left.entry.raw.cmp(&right.entry.raw))
        .then_with(|| left.timestamp_text.cmp(right.timestamp_text))
}

fn markdown_cell(value: &str) -> String {
    value
        .replace('|', "\\|")
        .replace('\r', "")
        .replace('\n', "<br>")
}

#[cfg(test)]
mod tests {
    use super::{
        build_event_timeline, parse_window_seconds, render_event_timeline_markdown,
        EventTimelineFilter,
    };
    use crate::log_bookmarks::Bookmark;
    use crate::LogStore;

    fn entries() -> Vec<crate::LogEntry> {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            5,
            r#"{"timestamp":"2025-01-01T00:00:22Z","level":"ERROR","message":"request failed"}"#,
        );
        store.append_line(
            "worker.log",
            8,
            r#"{"timestamp":"2025-01-01T00:00:04Z","level":"INFO","message":"request started"}"#,
        );
        store.append_line("api.log", 6, r#"{"timestamp":"2025-01-01T00:00:19Z","level":"ERROR","message":"request retry failed"}"#);
        store.entries
    }

    fn bookmark(source: &str, line_number: usize) -> Bookmark {
        Bookmark {
            id: String::new(),
            source: source.to_string(),
            line_number,
            timestamp: None,
            level: None,
            message: String::new(),
            raw: String::new(),
            note: String::new(),
            context: Vec::new(),
            updated_at: 0,
        }
    }

    #[test]
    fn parses_window_units_and_rejects_invalid_windows() {
        assert_eq!(parse_window_seconds("30").unwrap(), 30);
        assert_eq!(parse_window_seconds("5m").unwrap(), 300);
        assert_eq!(parse_window_seconds("2 hours").unwrap(), 7_200);
        assert_eq!(parse_window_seconds("1小时").unwrap(), 3_600);
        assert_eq!(parse_window_seconds("1d").unwrap(), 86_400);
        assert_eq!(parse_window_seconds("2 day").unwrap(), 172_800);
        assert_eq!(parse_window_seconds("3days").unwrap(), 259_200);
        assert_eq!(parse_window_seconds("4天").unwrap(), 345_600);
        assert!(parse_window_seconds("0s").is_err());
        assert!(parse_window_seconds("3weeks").is_err());
    }

    #[test]
    fn aggregates_out_of_order_entries_into_epoch_aligned_buckets() {
        let timeline = build_event_timeline(
            &entries(),
            &[],
            &EventTimelineFilter {
                window_seconds: 10,
                ..EventTimelineFilter::default()
            },
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 3);
        assert_eq!(timeline.events.len(), 3);
        assert_eq!(timeline.events[0].bucket_start, 1_735_689_600.0);
        assert_eq!(timeline.events[0].hit_count, 1);
        assert_eq!(timeline.events[0].first_time, "2025-01-01T00:00:04Z");
        assert_eq!(timeline.events[1].hit_count, 1);
        assert_eq!(timeline.events[1].first_time, "2025-01-01T00:00:19Z");
        assert_eq!(timeline.events[1].last_time, "2025-01-01T00:00:19Z");
        assert_eq!(timeline.events[1].source_counts.get("api.log"), Some(&1));
        assert_eq!(timeline.events[2].hit_count, 1);
        assert_eq!(timeline.events[2].first_time, "2025-01-01T00:00:22Z");
        assert_eq!(timeline.events[2].last_time, "2025-01-01T00:00:22Z");
        assert_eq!(timeline.events[2].source_counts.get("api.log"), Some(&1));
    }

    #[test]
    fn applies_query_level_and_inclusive_time_filters_and_marks_bookmarks() {
        let entries = entries();
        let bookmarks = vec![Bookmark {
            id: String::new(),
            source: "api.log".to_string(),
            line_number: 6,
            timestamp: None,
            level: None,
            message: String::new(),
            raw: String::new(),
            note: String::new(),
            context: Vec::new(),
            updated_at: 0,
        }];
        let timeline = build_event_timeline(
            &entries,
            &bookmarks,
            &EventTimelineFilter {
                window_seconds: 60,
                query: "RETRY failed".to_string(),
                level: Some("error".to_string()),
                from: Some("2025-01-01T00:00:19Z".to_string()),
                to: Some("2025-01-01T00:00:19Z".to_string()),
            },
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 1);
        assert!(timeline.events[0].representative_hit.bookmarked);
        assert_eq!(timeline.events[0].representative_hit.line_number, 6);
    }

    #[test]
    fn preserves_nonrepresentative_bookmarks_in_deterministic_time_order() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            30,
            r#"{"timestamp":"2025-01-01T00:00:30Z","message":"later bookmark"}"#,
        );
        store.append_line(
            "worker.log",
            20,
            r#"{"timestamp":"2025-01-01T00:00:20Z","message":"worker bookmark"}"#,
        );
        store.append_line(
            "api.log",
            10,
            r#"{"timestamp":"2025-01-01T00:00:10Z","message":"earliest representative"}"#,
        );
        store.append_line(
            "alpha.log",
            5,
            r#"{"timestamp":"2025-01-01T00:00:20Z","message":"alpha bookmark"}"#,
        );
        let mut entries = store.entries;
        let bookmarks = vec![
            bookmark("api.log", 30),
            bookmark("worker.log", 20),
            bookmark("alpha.log", 5),
        ];
        let filter = EventTimelineFilter {
            window_seconds: 60,
            ..EventTimelineFilter::default()
        };
        let timeline = build_event_timeline(&entries, &bookmarks, &filter).unwrap();

        assert_eq!(timeline.events.len(), 1);
        let event = &timeline.events[0];
        assert_eq!(event.representative_hit.line_number, 10);
        assert!(!event.representative_hit.bookmarked);
        assert_eq!(
            event
                .bookmarked_hits
                .iter()
                .map(|hit| (hit.source.as_str(), hit.line_number))
                .collect::<Vec<_>>(),
            vec![("alpha.log", 5), ("worker.log", 20), ("api.log", 30)]
        );
        assert!(event.bookmarked_hits.iter().all(|hit| hit.bookmarked));
        let markdown = render_event_timeline_markdown(&timeline);
        for hit in &event.bookmarked_hits {
            assert!(markdown.contains(&format!("{}:{} ★", hit.source, hit.line_number)));
            assert!(markdown.contains(&hit.raw));
        }
        let serialized = serde_json::to_value(&timeline).unwrap();
        assert_eq!(
            serialized["events"][0]["bookmarked_hits"][0]["source"],
            "alpha.log"
        );
        entries.reverse();
        let reversed_timeline = build_event_timeline(&entries, &bookmarks, &filter).unwrap();
        assert_eq!(
            serialized,
            serde_json::to_value(&reversed_timeline).unwrap()
        );
    }

    #[test]
    fn preserves_all_bookmarks_that_cannot_be_bucketed() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            9,
            r#"{"timestamp":"invalid","message":"invalid timestamp bookmark"}"#,
        );
        store.append_line(
            "worker.log",
            2,
            r#"{"message":"worker missing timestamp bookmark"}"#,
        );
        store.append_line("api.log", 7, r#"{"message":"missing timestamp bookmark"}"#);
        store.append_line("api.log", 3, r#"{"message":"unbookmarked representative"}"#);
        store.append_line(
            "api.log",
            8,
            r#"{"timestamp":1e30,"message":"unbucketable timestamp bookmark"}"#,
        );
        let mut entries = store.entries;
        let bookmarks = vec![
            bookmark("api.log", 9),
            bookmark("worker.log", 2),
            bookmark("api.log", 7),
            bookmark("api.log", 8),
        ];
        let filter = EventTimelineFilter {
            window_seconds: 60,
            ..EventTimelineFilter::default()
        };
        let timeline = build_event_timeline(&entries, &bookmarks, &filter).unwrap();

        assert!(timeline.events.is_empty());
        assert_eq!(timeline.untimestamped_hit_count, 5);
        assert_eq!(
            timeline
                .untimestamped_bookmarked_hits
                .iter()
                .map(|hit| (hit.source.as_str(), hit.line_number))
                .collect::<Vec<_>>(),
            vec![
                ("api.log", 7),
                ("api.log", 8),
                ("api.log", 9),
                ("worker.log", 2)
            ]
        );
        assert!(timeline
            .untimestamped_bookmarked_hits
            .iter()
            .all(|hit| hit.bookmarked));
        assert_eq!(
            timeline.untimestamped_bookmarked_hits[1]
                .timestamp
                .as_deref(),
            Some("1e+30")
        );
        let markdown = render_event_timeline_markdown(&timeline);
        assert!(markdown.contains("### 收藏命中"));
        for hit in &timeline.untimestamped_bookmarked_hits {
            assert!(markdown.contains(&format!(
                "| {} | {} | ★ | {} |",
                hit.source, hit.line_number, hit.raw
            )));
        }
        let serialized = serde_json::to_value(&timeline).unwrap();
        assert_eq!(
            serialized["untimestamped_bookmarked_hits"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        entries.reverse();
        let reversed_timeline = build_event_timeline(&entries, &bookmarks, &filter).unwrap();
        assert_eq!(
            serialized,
            serde_json::to_value(&reversed_timeline).unwrap()
        );
    }

    #[test]
    fn reports_missing_and_invalid_timestamps_only_without_time_bounds() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            10,
            r#"{"timestamp":"not-a-time","level":"ERROR","message":"timeout later"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"level":"ERROR","message":"timeout bookmarked"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"level":"ERROR","message":"timeout earlier"}"#,
        );
        store.append_line(
            "api.log",
            11,
            r#"{"timestamp":"2020-01-01T00:00:00Z","level":"ERROR","message":"timeout outside range"}"#,
        );
        store.append_line(
            "api.log",
            12,
            r#"{"timestamp":"invalid","level":"WARN","message":"timeout other level"}"#,
        );
        store.append_line(
            "api.log",
            13,
            r#"{"timestamp":"invalid","level":"ERROR","message":"unrelated"}"#,
        );
        let bookmarks = vec![Bookmark {
            id: String::new(),
            source: "api.log".to_string(),
            line_number: 4,
            timestamp: None,
            level: None,
            message: String::new(),
            raw: String::new(),
            note: String::new(),
            context: Vec::new(),
            updated_at: 0,
        }];

        let filter = EventTimelineFilter {
            window_seconds: 60,
            query: "timeout".to_string(),
            level: Some("ERROR".to_string()),
            from: Some("2025-01-01".to_string()),
            to: Some("2025-01-02".to_string()),
        };
        let bounded_timeline = build_event_timeline(&store.entries, &bookmarks, &filter).unwrap();

        assert_eq!(bounded_timeline.matched_count, 0);
        assert_eq!(bounded_timeline.events.len(), 0);
        assert_eq!(bounded_timeline.untimestamped_hit_count, 0);

        let timeline = build_event_timeline(
            &store.entries,
            &bookmarks,
            &EventTimelineFilter {
                from: None,
                to: None,
                ..filter
            },
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 4);
        assert_eq!(timeline.events.len(), 1);
        assert_eq!(timeline.untimestamped_hit_count, 3);
        assert_eq!(
            timeline.untimestamped_source_counts.get("api.log"),
            Some(&3)
        );
        assert_eq!(timeline.untimestamped_representative_hits.len(), 2);
        assert_eq!(timeline.untimestamped_representative_hits[0].line_number, 3);
        assert_eq!(
            timeline.untimestamped_representative_hits[0].timestamp,
            None
        );
        assert!(!timeline.untimestamped_representative_hits[0].bookmarked);
        assert_eq!(timeline.untimestamped_representative_hits[1].line_number, 4);
        assert!(timeline.untimestamped_representative_hits[1].bookmarked);
        let markdown = render_event_timeline_markdown(&timeline);
        assert!(markdown.contains("无时间或无法分桶的命中"));
        assert!(markdown.contains("api.log (3)"));
        assert!(markdown.contains("api.log | 4 | ★"));
    }

    #[test]
    fn reports_timestamped_entries_that_cannot_fit_an_epoch_bucket() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":1e30,"level":"ERROR","message":"large timestamp"}"#,
        );

        let timeline = build_event_timeline(
            &store.entries,
            &[],
            &EventTimelineFilter {
                window_seconds: 60,
                ..EventTimelineFilter::default()
            },
        )
        .unwrap();

        assert_eq!(timeline.matched_count, 1);
        assert_eq!(timeline.untimestamped_hit_count, 1);
        assert_eq!(
            timeline.untimestamped_representative_hits[0]
                .timestamp
                .as_deref(),
            Some("1e+30")
        );
    }

    #[test]
    fn returns_an_empty_serializable_timeline_and_markdown_for_no_matches() {
        let timeline = build_event_timeline(
            &entries(),
            &[],
            &EventTimelineFilter {
                window_seconds: 60,
                query: "not present".to_string(),
                ..EventTimelineFilter::default()
            },
        )
        .unwrap();
        assert!(timeline.events.is_empty());
        assert_eq!(timeline.matched_count, 0);
        assert!(render_event_timeline_markdown(&timeline).contains("没有带时间戳的事件"));
        assert!(serde_json::to_string(&timeline).is_ok());
    }
}
