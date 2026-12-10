use serde::Serialize;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

pub mod log_bookmarks;
pub mod log_diff;
pub use log_bookmarks::{bookmark_id, Bookmark, BookmarkContext, BookmarkFilter, BookmarkStore};
pub use log_diff::{compare_sources, DiffEntry, DiffItem, DiffSummary};

#[derive(Clone, Debug, Serialize)]
pub struct LogEntry {
    pub id: usize,
    pub source: String,
    pub line_number: usize,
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
        let raw = raw.into();
        let (timestamp, level, message, fields) = parse_line(&raw);
        let id = self.entries.len();
        self.entries.push(LogEntry {
            id,
            source: source.into(),
            line_number,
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
                        .is_none_or(|time| compare_timestamps(time, from).is_lt())
                    {
                        return false;
                    }
                }
                if let Some(to) = &filter.to {
                    let upper_bound = date_upper_bound(to);
                    if entry
                        .timestamp
                        .as_deref()
                        .is_none_or(|time| compare_timestamps(time, &upper_bound).is_gt())
                    {
                        return false;
                    }
                }
                if let Some(field) = field {
                    let Some(field_value) = entry.fields.get(field) else {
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
        if id >= self.entries.len() {
            return Vec::new();
        }
        let start = id.saturating_sub(before);
        let end = id
            .saturating_add(after)
            .saturating_add(1)
            .min(self.entries.len());
        self.entries[start..end].iter().collect()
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

    let level = detect_level(raw);
    let timestamp = raw.split_whitespace().find_map(|token| {
        let timestamp =
            token.trim_matches(|character: char| matches!(character, '[' | ']' | ',' | ';'));
        (timestamp.len() >= 10
            && timestamp.as_bytes().get(4) == Some(&b'-')
            && timestamp.as_bytes().get(7) == Some(&b'-'))
        .then(|| timestamp.to_string())
    });
    let mut fields = BTreeMap::new();
    if let Some(level) = &level {
        fields.insert("level".to_string(), level.clone());
    }
    (timestamp, level, raw.to_string(), fields)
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
    .find(|level| {
        upper.match_indices(**level).any(|(index, _)| {
            let before = upper[..index].chars().next_back();
            let after = upper[index + level.len()..].chars().next();
            before.is_none_or(|ch| !ch.is_ascii_alphanumeric())
                && after.is_none_or(|ch| !ch.is_ascii_alphanumeric())
        })
    })
    .map(|level| level.to_string())
}

fn compare_timestamps(left: &str, right: &str) -> Ordering {
    match (epoch_seconds(left), epoch_seconds(right)) {
        (Some(left), Some(right)) => left.partial_cmp(&right).unwrap_or(Ordering::Equal),
        _ => left.cmp(right),
    }
}

fn date_upper_bound(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() == 10 && bytes.get(4) == Some(&b'-') && bytes.get(7) == Some(&b'-') {
        format!("{value}T23:59:59.999999999")
    } else {
        value.to_string()
    }
}

fn epoch_seconds(value: &str) -> Option<f64> {
    if let Ok(mut timestamp) = value.parse::<f64>() {
        if !timestamp.is_finite() {
            return None;
        }
        let magnitude = timestamp.abs();
        if magnitude >= 100_000_000_000_000.0 {
            timestamp /= 1_000_000.0;
        } else if magnitude >= 100_000_000_000.0 {
            timestamp /= 1_000.0;
        }
        return Some(timestamp);
    }

    let bytes = value.as_bytes();
    if bytes.len() < 10 || bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year = value.get(0..4)?.parse::<i64>().ok()?;
    let month = value.get(5..7)?.parse::<i64>().ok()?;
    let day = value.get(8..10)?.parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let mut seconds_in_day = 0.0;
    let mut offset_seconds = 0.0;
    if bytes.len() > 10 {
        let separator = *bytes.get(10)?;
        if !matches!(separator, b'T' | b't' | b' ') {
            return None;
        }
        let time = &value[11..];
        let hour = time.get(0..2)?.parse::<f64>().ok()?;
        let minute = time.get(3..5)?.parse::<f64>().ok()?;
        let mut second_end = 8;
        let second = time.get(6..8)?.parse::<f64>().ok()?;
        if time.as_bytes().get(8) == Some(&b'.') {
            second_end = time[9..]
                .find(|ch: char| !ch.is_ascii_digit())
                .map_or(time.len(), |index| index + 9);
        }
        let fraction = time
            .get(8..second_end)
            .filter(|fraction| fraction.starts_with('.'))
            .and_then(|fraction| format!("0{fraction}").parse::<f64>().ok())
            .unwrap_or(0.0);
        seconds_in_day = hour * 3600.0 + minute * 60.0 + second + fraction;

        if let Some(zone) = time.get(second_end..) {
            if zone.eq_ignore_ascii_case("z") {
                offset_seconds = 0.0;
            } else if zone.len() >= 6 && (zone.starts_with('+') || zone.starts_with('-')) {
                let sign = if zone.starts_with('+') { 1.0 } else { -1.0 };
                let hours = zone.get(1..3)?.parse::<f64>().ok()?;
                let minutes = zone.get(4..6)?.parse::<f64>().ok()?;
                offset_seconds = sign * (hours * 3600.0 + minutes * 60.0);
            } else if !zone.is_empty() {
                return None;
            }
        }
    }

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
    let days_since_epoch = era * 146_097 + day_of_era - 719_468;
    Some(days_since_epoch as f64 * 86_400.0 + seconds_in_day - offset_seconds)
}

#[cfg(test)]
mod tests {
    use super::{LogStore, SearchFilter};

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
}
