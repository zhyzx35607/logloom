use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

pub mod context_window;
pub mod diagnostic_exports;
pub mod error_groups;
pub mod error_peaks;
pub mod error_timeline;
pub mod error_trend;
pub mod event_timeline;
pub mod field_stats;
pub mod filtered_log_export;
pub mod incident_brief;
pub mod live_tail;
pub mod log_bookmarks;
pub mod log_comparison;
pub mod log_diff;
pub mod log_level_insights;
pub mod multiline_events;
pub mod request_threads;
pub mod request_timeline;
pub mod request_trace_html;
pub mod request_trail;
pub mod run_comparison;
pub mod saved_searches;
pub mod time_bucket_summary;
pub mod time_navigation;
pub mod time_window_context;
pub mod volume_timeline;
pub use error_groups::{
    error_message_ranking_report, ErrorMessageRanking, ErrorMessageRankingReport,
};
pub use error_peaks::{build_error_peaks, ErrorPeakBucket, ErrorPeakGranularity, ErrorPeaks};
pub use error_timeline::{
    build_error_timeline, ErrorTimeline, ErrorTimelineBucket, ErrorTimelineFilter,
    ErrorTimelineRecord,
};
pub use error_trend::{
    build_error_trend, ErrorTrend, ErrorTrendBucket, ErrorTrendFilter, ErrorTrendPeak,
    ErrorTrendRecord, ErrorTrendTopError,
};
pub use event_timeline::{
    build_event_timeline, parse_window_seconds, render_event_timeline_markdown, EventTimeline,
    EventTimelineEvent, EventTimelineFilter, EventTimelineHit,
};
pub use incident_brief::render_incident_brief;
pub use log_bookmarks::{bookmark_id, Bookmark, BookmarkContext, BookmarkFilter, BookmarkStore};
pub use log_comparison::{
    compare_entries as compare_log_entries, compare_entries_with_normalization, compare_error_logs,
    compare_error_windows, compare_files, compare_files_with_normalization,
    compare_sources as compare_log_sources, compare_sources_with_normalization, CompareResult,
    CompareRow, CompareStatus, ComparisonKind, ComparisonResult, ComparisonRow, ComparisonWindow,
    ErrorLogChangeCounts, ErrorLogChangeKind, ErrorLogComparison, ErrorLogComparisonRow,
    ErrorLogComparisonSide, ErrorLogTimestampRange, ErrorWindowChangeCounts, ErrorWindowChangeKind,
    ErrorWindowComparison, ErrorWindowComparisonRow,
};
pub use log_diff::{compare_sources, DiffEntry, DiffItem, DiffSummary};
pub use multiline_events::{
    detect_events, detect_events_with_source, detect_numbered_events, EventKind, EventLine,
    MultilineEvent,
};
pub use saved_searches::{SavedSearch, SavedSearchStore};
pub use time_bucket_summary::{
    build_time_bucket_summary, TimeBucketSummary, TimeBucketSummaryBucket, TimeBucketSummaryPeak,
};
pub use time_navigation::TimeBucket;
pub use time_window_context::{
    build_time_window_context, render_time_window_context_markdown, TimeWindowContextEntry,
    TimeWindowContextReport,
};
pub use volume_timeline::{
    build_volume_timeline, recommended_granularity, VolumeBucket, VolumeTimeline,
    VolumeTimelineGranularity,
};

#[derive(Clone, Debug, Serialize)]
pub struct LogEntry {
    pub id: usize,
    pub source: String,
    pub line_number: usize,
    #[serde(skip)]
    pub file_generation: u64,
    pub timestamp: Option<String>,
    pub level: Option<String>,
    pub message: String,
    pub raw: String,
    pub fields: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default)]
pub struct SearchFilter {
    pub query: String,
    pub level: Option<String>,
    pub source: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub field: Option<String>,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LogStore {
    pub entries: Vec<LogEntry>,
}

impl LogStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_path(&mut self, path: &Path) -> io::Result<()> {
        let file = File::open(path)?;
        self.load_reader(BufReader::new(file), path.display().to_string())
    }

    pub fn load_reader<R: BufRead>(
        &mut self,
        reader: R,
        source: impl Into<String>,
    ) -> io::Result<()> {
        let source = source.into();
        for (line_number, line) in reader.lines().enumerate() {
            self.append_line(source.clone(), line_number + 1, line?);
        }
        Ok(())
    }

    pub fn append_line(
        &mut self,
        source: impl Into<String>,
        line_number: usize,
        raw: impl Into<String>,
    ) -> usize {
        self.append_line_in_generation(source, line_number, 0, raw)
    }

    pub fn append_line_in_generation(
        &mut self,
        source: impl Into<String>,
        line_number: usize,
        file_generation: u64,
        raw: impl Into<String>,
    ) -> usize {
        let raw = raw.into();
        let (timestamp, level, message, fields) = parse_line(&raw);
        let id = self.entries.len();
        self.entries.push(LogEntry {
            id,
            source: source.into(),
            line_number,
            file_generation,
            timestamp,
            level,
            message,
            raw,
            fields,
        });
        id
    }

    pub fn search(&self, filter: &SearchFilter) -> Vec<usize> {
        let query_terms = filter
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        let level = filter.level.as_deref().map(str::to_lowercase);
        let source = filter.source.as_deref();
        let field = filter.field.as_deref();
        let value = filter.value.as_deref().map(str::to_lowercase);

        self.entries
            .iter()
            .filter(|entry| {
                if source.is_some_and(|source| entry.source != source) {
                    return false;
                }
                if let Some(level) = &level {
                    if !entry
                        .level
                        .as_deref()
                        .is_some_and(|entry_level| entry_level.eq_ignore_ascii_case(level))
                    {
                        return false;
                    }
                }
                if let Some(from) = &filter.from {
                    if entry
                        .timestamp
                        .as_deref()
                        .is_none_or(|time| !time_navigation::at_or_after(time, from))
                    {
                        return false;
                    }
                }
                if let Some(to) = &filter.to {
                    if entry
                        .timestamp
                        .as_deref()
                        .is_none_or(|time| !time_navigation::at_or_before(time, to))
                    {
                        return false;
                    }
                }
                if let Some(field) = field {
                    let Some(field_value) = entry.fields.get(field).or_else(|| {
                        entry
                            .fields
                            .iter()
                            .find(|(name, _)| name.eq_ignore_ascii_case(field))
                            .map(|(_, value)| value)
                    }) else {
                        return false;
                    };
                    if value
                        .as_deref()
                        .is_some_and(|value| !field_value.to_lowercase().contains(value))
                    {
                        return false;
                    }
                }
                let searchable = format!("{} {}", entry.raw, entry.message).to_lowercase();
                query_terms
                    .iter()
                    .all(|term| searchable.contains(term.as_str()))
            })
            .map(|entry| entry.id)
            .collect()
    }

    pub fn context(&self, id: usize, before: usize, after: usize) -> Vec<&LogEntry> {
        let Some(target) = self.entries.iter().find(|entry| entry.id == id) else {
            return Vec::new();
        };
        self.context_for_entry(target, before, after)
    }

    pub fn context_for_source_line(
        &self,
        source: &str,
        line_number: usize,
        before: usize,
        after: usize,
    ) -> Option<Vec<&LogEntry>> {
        let matching_entries = self
            .entries
            .iter()
            .filter(|entry| entry.source == source)
            .filter(|entry| entry.line_number == line_number)
            .collect::<Vec<_>>();
        let file_generation = matching_entries.first()?.file_generation;
        if matching_entries
            .iter()
            .any(|entry| entry.file_generation != file_generation)
        {
            return None;
        }
        let entries = self.source_entries(source, file_generation);
        let target = entries
            .iter()
            .find(|entry| entry.line_number == line_number)?;
        Some(self.context_for_entry(target, before, after))
    }

    fn source_entries(&self, source: &str, file_generation: u64) -> Vec<&LogEntry> {
        let mut entries = self
            .entries
            .iter()
            .filter(|entry| entry.source == source && entry.file_generation == file_generation)
            .collect::<Vec<_>>();
        entries.sort_by_key(|entry| (entry.line_number, entry.id));
        entries
    }

    fn context_for_entry(&self, target: &LogEntry, before: usize, after: usize) -> Vec<&LogEntry> {
        let entries = self.source_entries(&target.source, target.file_generation);
        let Some(position) = entries.iter().position(|entry| entry.id == target.id) else {
            return Vec::new();
        };
        let start = position.saturating_sub(before);
        let end = position
            .saturating_add(after)
            .saturating_add(1)
            .min(entries.len());
        entries[start..end].to_vec()
    }

    pub fn level_counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for entry in &self.entries {
            if let Some(level) = &entry.level {
                *counts.entry(level.to_ascii_uppercase()).or_insert(0) += 1;
            }
        }
        counts
    }

    pub fn keyword_counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for entry in &self.entries {
            let text = format!("{} {}", entry.level.as_deref().unwrap_or(""), entry.raw)
                .to_ascii_lowercase();
            for keyword in ["panic", "fatal", "error", "exception", "failed", "failure"] {
                if text.contains(keyword) {
                    *counts.entry(keyword.to_string()).or_insert(0) += 1;
                }
            }
        }
        counts
    }
}

fn parse_line(
    raw: &str,
) -> (
    Option<String>,
    Option<String>,
    String,
    BTreeMap<String, String>,
) {
    if let Ok(Value::Object(object)) = serde_json::from_str::<Value>(raw) {
        let mut fields = BTreeMap::new();
        for (key, value) in &object {
            flatten_value(key, value, &mut fields);
        }
        let timestamp = find_field(&fields, &["timestamp", "@timestamp", "time", "ts"]);
        let level = find_field(&fields, &["level", "severity", "lvl"]);
        let message = find_field(&fields, &["message", "msg", "log", "error"])
            .unwrap_or_else(|| raw.to_string());
        return (timestamp, level, message, fields);
    }

    let mut fields = parse_key_value_fields(raw);
    let level = find_field(&fields, &["level", "severity", "lvl"]).or_else(|| detect_level(raw));
    let tokens = raw.split_whitespace().collect::<Vec<_>>();
    let timestamp = find_field(&fields, &["timestamp", "@timestamp", "time", "ts"])
        .filter(|timestamp| time_navigation::parse_timestamp(timestamp).is_some())
        .or_else(|| {
            tokens.windows(2).find_map(|pair| {
                let date = trim_timestamp_token(pair[0]);
                let time = trim_timestamp_token(pair[1]);
                let combined = format!("{date} {time}");
                time_navigation::parse_timestamp(&combined).map(|_| combined)
            })
        })
        .or_else(|| {
            tokens.iter().enumerate().find_map(|(index, token)| {
                let timestamp = trim_timestamp_token(token);
                if index > 0 && timestamp.parse::<f64>().is_ok() {
                    return None;
                }
                time_navigation::parse_timestamp(timestamp).map(|_| timestamp.to_string())
            })
        });
    if let Some(level) = &level {
        if find_field(&fields, &["level"]).is_none() {
            fields.insert("level".to_string(), level.clone());
        }
    }
    (timestamp, level, raw.to_string(), fields)
}

fn parse_key_value_fields(raw: &str) -> BTreeMap<String, String> {
    let bytes = raw.as_bytes();
    let mut fields = BTreeMap::new();
    let mut cursor = 0;

    while cursor < bytes.len() {
        if matches!(bytes[cursor], b'\'' | b'"') {
            cursor = skip_quoted_value(bytes, cursor);
            continue;
        }
        if !is_field_key_start(bytes[cursor])
            || (cursor > 0 && !is_field_boundary(bytes[cursor - 1]))
        {
            cursor += 1;
            continue;
        }

        let key_start = cursor;
        while cursor < bytes.len() && is_field_key_continue(bytes[cursor]) {
            cursor += 1;
        }
        if bytes.get(cursor) != Some(&b'=') {
            if cursor < bytes.len() {
                cursor += 1;
            }
            continue;
        }
        let key = raw[key_start..cursor].to_string();
        cursor += 1;
        let value = match bytes.get(cursor) {
            Some(b'\'' | b'"') => {
                let (value, next_cursor) = parse_quoted_value(raw, cursor);
                cursor = next_cursor;
                value
            }
            _ => {
                let value_start = cursor;
                while cursor < bytes.len() && !bytes[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                raw[value_start..cursor]
                    .trim_end_matches([',', ';'])
                    .to_string()
            }
        };
        fields.insert(key, value);
    }

    fields
}

fn is_field_key_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'@')
}

fn is_field_key_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-' | b'@')
}

fn is_field_boundary(byte: u8) -> bool {
    byte.is_ascii_whitespace() || matches!(byte, b'[' | b'(' | b'{' | b',' | b';')
}

fn skip_quoted_value(bytes: &[u8], start: usize) -> usize {
    let quote = bytes[start];
    let mut cursor = start + 1;
    while cursor < bytes.len() {
        if bytes[cursor] == b'\\' {
            cursor = (cursor + 2).min(bytes.len());
        } else if bytes[cursor] == quote {
            return cursor + 1;
        } else {
            cursor += 1;
        }
    }
    cursor
}

fn parse_quoted_value(raw: &str, start: usize) -> (String, usize) {
    let bytes = raw.as_bytes();
    let quote = bytes[start];
    let mut cursor = start + 1;
    let mut value = String::new();
    while cursor < bytes.len() {
        match bytes[cursor] {
            byte if byte == quote => return (value, cursor + 1),
            b'\\' if cursor + 1 < bytes.len() => {
                cursor += 1;
                match bytes[cursor] {
                    b'n' => value.push('\n'),
                    b'r' => value.push('\r'),
                    b't' => value.push('\t'),
                    escaped if escaped == quote || escaped == b'\\' => value.push(escaped as char),
                    escaped => {
                        value.push('\\');
                        value.push(escaped as char);
                    }
                }
                cursor += 1;
            }
            _ => {
                let character = raw[cursor..]
                    .chars()
                    .next()
                    .expect("cursor is within the string");
                value.push(character);
                cursor += character.len_utf8();
            }
        }
    }
    (value, cursor)
}

fn trim_timestamp_token(token: &str) -> &str {
    token.trim_matches(|character: char| matches!(character, '[' | ']' | ',' | ';'))
}

fn flatten_value(prefix: &str, value: &Value, fields: &mut BTreeMap<String, String>) {
    match value {
        Value::Object(object) => {
            for (key, nested) in object {
                let path = format!("{prefix}.{key}");
                flatten_value(&path, nested, fields);
            }
        }
        Value::String(text) => {
            fields.insert(prefix.to_string(), text.clone());
        }
        Value::Null => {
            fields.insert(prefix.to_string(), String::new());
        }
        other => {
            fields.insert(prefix.to_string(), other.to_string());
        }
    }
}

fn find_field(fields: &BTreeMap<String, String>, candidates: &[&str]) -> Option<String> {
    candidates.iter().find_map(|candidate| {
        fields
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(candidate))
            .map(|(_, value)| value.clone())
    })
}

fn detect_level(raw: &str) -> Option<String> {
    let upper = raw.to_ascii_uppercase();
    [
        "TRACE", "DEBUG", "INFO", "WARN", "WARNING", "ERROR", "FATAL", "CRITICAL",
    ]
    .iter()
    .filter_map(|level| {
        upper.match_indices(*level).find_map(|(index, _)| {
            let before = upper[..index].chars().next_back();
            let after = upper[index + level.len()..].chars().next();
            (before.is_none_or(|ch| !ch.is_ascii_alphanumeric())
                && after.is_none_or(|ch| !ch.is_ascii_alphanumeric()))
            .then_some((index, *level))
        })
    })
    .min_by_key(|(index, _)| *index)
    .map(|(_, level)| level.to_string())
}

#[cfg(test)]
mod tests {
    use super::{parse_key_value_fields, LogStore, SearchFilter};
    use std::io::Cursor;

    fn context_lines(context: Vec<&super::LogEntry>) -> Vec<(String, usize, String)> {
        context
            .into_iter()
            .map(|entry| (entry.source.clone(), entry.line_number, entry.raw.clone()))
            .collect()
    }

    #[test]
    fn search_filters_by_source() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "INFO api ready");
        store.append_line("worker.log", 1, "ERROR worker failed");

        let results = store.search(&SearchFilter {
            source: Some("worker.log".to_string()),
            ..SearchFilter::default()
        });

        assert_eq!(results, vec![1]);
    }

    #[test]
    fn search_filters_by_field_and_combines_search_conditions() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-10T10:00:00Z","level":"ERROR","user":"Alice.Admin","message":"login failed"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-11T10:00:00Z","level":"INFO","user":"Alice.Admin","message":"login succeeded"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2026-12-12T10:00:00Z","level":"ERROR","user":"Bob","message":"login failed"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"timestamp":"2026-12-12T10:00:00Z","level":"ERROR","username":"Alice.Admin","message":"login failed"}"#,
        );

        assert_eq!(
            store.search(&SearchFilter {
                field: Some("USER".to_string()),
                ..SearchFilter::default()
            }),
            vec![0, 1, 2]
        );
        assert_eq!(
            store.search(&SearchFilter {
                field: Some("USER".to_string()),
                value: Some("ALICE".to_string()),
                ..SearchFilter::default()
            }),
            vec![0, 1]
        );
        assert_eq!(
            store.search(&SearchFilter {
                query: "login failed".to_string(),
                level: Some("ERROR".to_string()),
                from: Some("2026-12-10".to_string()),
                to: Some("2026-12-12".to_string()),
                field: Some("USER".to_string()),
                value: Some("ALICE".to_string()),
                ..SearchFilter::default()
            }),
            vec![0]
        );
    }

    #[test]
    fn ordinary_text_does_not_block_key_value_parsing() {
        let fields = parse_key_value_fields("request failed before retry; host=api-1");

        assert_eq!(fields.get("host").map(String::as_str), Some("api-1"));
        assert_eq!(fields.len(), 1);
    }

    #[test]
    fn time_filters_exclude_undated_stack_frames_and_message_counts() {
        let mut store = LogStore::new();
        store
            .load_reader(
                Cursor::new(include_str!("../tests/fixtures/stacktrace.log")),
                "stacktrace.log",
            )
            .unwrap();
        store.append_line("counts.log", 1, "INFO processed 41 requests");

        for id in [2, 4, 17, 21] {
            assert_eq!(store.entries[id].timestamp, None);
        }
        assert!(store
            .search(&SearchFilter {
                to: Some("2026-12-10".to_string()),
                ..SearchFilter::default()
            })
            .is_empty());

        // 行首的 Unix 时间戳仍可使用完整的秒数范围。
        store.append_line("epoch.log", 1, "41 INFO early epoch timestamp");
        assert_eq!(store.entries[22].timestamp.as_deref(), Some("41"));
    }

    #[test]
    fn plain_text_level_uses_the_first_level_marker() {
        let mut store = LogStore::new();
        store.append_line("app.log", 1, "ERROR request contained TRACE text");
        store.append_line("app.log", 2, "INFO request later reported ERROR");

        assert_eq!(store.entries[0].level.as_deref(), Some("ERROR"));
        assert_eq!(store.entries[1].level.as_deref(), Some("INFO"));
    }

    #[test]
    fn context_stays_with_source_and_follows_source_line_order() {
        let mut store = LogStore::new();
        let target_id = store.append_line("api.log", 30, "api 30");
        store.append_line("worker.log", 1, "worker 1");
        store.append_line("api.log", 10, "api 10");
        store.append_line("worker.log", 2, "worker 2");
        store.append_line("api.log", 20, "api 20");

        assert_eq!(
            context_lines(store.context(target_id, 1, 1)),
            vec![
                ("api.log".to_string(), 20, "api 20".to_string()),
                ("api.log".to_string(), 30, "api 30".to_string()),
            ]
        );
        assert_eq!(
            context_lines(store.context_for_source_line("api.log", 10, 1, 1).unwrap()),
            vec![
                ("api.log".to_string(), 10, "api 10".to_string()),
                ("api.log".to_string(), 20, "api 20".to_string()),
            ]
        );
    }

    #[test]
    fn context_counts_records_for_non_contiguous_lines_and_handles_boundaries() {
        let mut store = LogStore::new();
        let first_id = store.append_line("api.log", 2, "api 2");
        store.append_line("api.log", 7, "api 7");
        let last_id = store.append_line("api.log", 100, "api 100");

        assert_eq!(
            context_lines(store.context(first_id, 10, 0)),
            vec![("api.log".to_string(), 2, "api 2".to_string())]
        );
        assert_eq!(
            context_lines(store.context(last_id, 0, 10)),
            vec![("api.log".to_string(), 100, "api 100".to_string())]
        );
        assert!(store.context(999, 1, 1).is_empty());
        assert!(store
            .context_for_source_line("missing.log", 1, 1, 1)
            .is_none());
    }

    #[test]
    fn duplicate_source_lines_use_insertion_order_for_stable_windows() {
        let mut store = LogStore::new();
        store.append_line("api.log", 2, "api first 2");
        let second_id = store.append_line("api.log", 2, "api second 2");
        store.append_line("api.log", 3, "api 3");

        assert_eq!(
            context_lines(store.context_for_source_line("api.log", 2, 0, 0).unwrap()),
            vec![("api.log".to_string(), 2, "api first 2".to_string())]
        );
        assert_eq!(
            context_lines(store.context(second_id, 1, 1)),
            vec![
                ("api.log".to_string(), 2, "api first 2".to_string()),
                ("api.log".to_string(), 2, "api second 2".to_string()),
                ("api.log".to_string(), 3, "api 3".to_string()),
            ]
        );
    }

    #[test]
    fn source_line_context_rejects_locations_reused_after_rotation() {
        let mut store = LogStore::new();
        store.append_line_in_generation("api.log", 1, 0, "old file line");
        store.append_line_in_generation("api.log", 1, 1, "replacement file line");

        assert!(store.context_for_source_line("api.log", 1, 1, 1).is_none());
        assert_eq!(
            context_lines(store.context(1, 1, 1)),
            vec![(
                "api.log".to_string(),
                1,
                "replacement file line".to_string()
            )]
        );
    }
}
