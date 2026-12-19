use crate::{time_navigation, LogEntry};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

struct MatchedEntry<'a> {
    entry: &'a LogEntry,
    timestamp_seconds: Option<f64>,
}

/// Render matching log entries as a Chinese Markdown incident brief.
///
/// Unknown IDs are ignored, and duplicate IDs are only rendered once.
pub fn render_incident_brief(entries: &[LogEntry], matching_ids: &[usize]) -> String {
    let matching_ids = matching_ids.iter().copied().collect::<HashSet<_>>();
    let mut matched_entries = entries
        .iter()
        .filter(|entry| matching_ids.contains(&entry.id))
        .map(|entry| MatchedEntry {
            entry,
            timestamp_seconds: entry
                .timestamp
                .as_deref()
                .and_then(time_navigation::parse_timestamp),
        })
        .collect::<Vec<_>>();

    matched_entries.sort_by(|left, right| {
        match (left.timestamp_seconds, right.timestamp_seconds) {
            (Some(left_time), Some(right_time)) => left_time
                .partial_cmp(&right_time)
                .unwrap_or(Ordering::Equal),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
    });

    let mut markdown = format!("# 事件摘要\n\n- 匹配数：{}\n", matched_entries.len());

    if matched_entries.is_empty() {
        markdown.push_str("- 匹配记录时间范围：无\n\n没有匹配到任何日志记录。\n");
        return markdown;
    }

    let timestamped_entries = matched_entries
        .iter()
        .filter(|matched| matched.timestamp_seconds.is_some())
        .collect::<Vec<_>>();
    if let (Some(first), Some(last)) = (timestamped_entries.first(), timestamped_entries.last()) {
        markdown.push_str(&format!(
            "- 匹配记录时间范围：{} 至 {}\n",
            markdown_code(first.entry.timestamp.as_deref().unwrap_or_default()),
            markdown_code(last.entry.timestamp.as_deref().unwrap_or_default()),
        ));
    } else {
        markdown.push_str("- 匹配记录时间范围：暂无可用时间戳\n");
    }

    let untimestamped_count = matched_entries.len() - timestamped_entries.len();
    if untimestamped_count > 0 {
        markdown.push_str(&format!("- 无可用时间戳：{untimestamped_count} 条\n"));
    }

    let mut level_counts = BTreeMap::<String, usize>::new();
    for matched in &matched_entries {
        let level = matched
            .entry
            .level
            .as_deref()
            .map(str::trim)
            .filter(|level| !level.is_empty())
            .map(str::to_ascii_uppercase)
            .unwrap_or_else(|| "未知".to_string());
        *level_counts.entry(level).or_default() += 1;
    }

    markdown.push_str("\n## 级别计数\n");
    for (level, count) in level_counts {
        markdown.push_str(&format!("- {}：{}\n", markdown_code(&level), count));
    }

    markdown.push_str("\n## 匹配记录（按时间升序；无时间戳记录置后）\n");
    for matched in matched_entries.drain(..) {
        let entry = matched.entry;
        let timestamp = entry
            .timestamp
            .as_deref()
            .filter(|_| matched.timestamp_seconds.is_some())
            .map(markdown_code)
            .unwrap_or_else(|| "无时间戳".to_string());
        let level = entry
            .level
            .as_deref()
            .map(str::trim)
            .filter(|level| !level.is_empty())
            .map(markdown_code)
            .unwrap_or_else(|| "未知".to_string());
        let location = format!("{}:{}", entry.source, entry.line_number);

        if is_important_error(entry.level.as_deref()) {
            markdown.push_str(&format!(
                "\n### **重点错误** · {} · {} · 级别 {}\n\n",
                timestamp,
                markdown_code(&location),
                level,
            ));
        } else {
            markdown.push_str(&format!(
                "\n### {} · {} · 级别 {}\n\n",
                timestamp,
                markdown_code(&location),
                level,
            ));
        }
        markdown.push_str(&fenced_raw(&entry.raw));
        markdown.push('\n');
    }

    markdown
}

fn is_important_error(level: Option<&str>) -> bool {
    level.is_some_and(|level| {
        matches!(
            level.trim().to_ascii_uppercase().as_str(),
            "ERROR" | "FATAL" | "CRITICAL" | "SEVERE" | "PANIC"
        )
    })
}

fn markdown_code(value: &str) -> String {
    let longest_backtick_run = longest_run(value, '`');
    let delimiter = "`".repeat(longest_backtick_run + 1);
    if value.starts_with(char::is_whitespace) || value.ends_with(char::is_whitespace) {
        format!("{delimiter} {value} {delimiter}")
    } else {
        format!("{delimiter}{value}{delimiter}")
    }
}

fn fenced_raw(raw: &str) -> String {
    let delimiter = "`".repeat(longest_run(raw, '`').max(2) + 1);
    let mut fenced = format!("{delimiter}text\n{raw}");
    if !raw.ends_with('\n') {
        fenced.push('\n');
    }
    fenced.push_str(&delimiter);
    fenced.push('\n');
    fenced
}

fn longest_run(value: &str, character: char) -> usize {
    let mut longest = 0;
    let mut current = 0;
    for candidate in value.chars() {
        if candidate == character {
            current += 1;
            longest = longest.max(current);
        } else {
            current = 0;
        }
    }
    longest
}

#[cfg(test)]
mod tests {
    use super::render_incident_brief;
    use crate::LogStore;

    #[test]
    fn renders_summary_and_time_sorted_records_with_safe_fences() {
        let mut store = LogStore::new();
        let later_id = store.append_line(
            "/var/log/api.log",
            42,
            r#"{"timestamp":"2026-12-18T10:15:00Z","level":"ERROR","message":"handler failed with ``` marker"}"#,
        );
        let earlier_id = store.append_line(
            "/var/log/worker.log",
            7,
            r#"{"timestamp":"2026-12-18T10:14:00Z","level":"INFO","message":"worker ready"}"#,
        );
        let undated_id = store.append_line("/var/log/api.log", 43, "WARN retry pending");

        let markdown = render_incident_brief(
            &store.entries,
            &[later_id, earlier_id, undated_id, later_id, usize::MAX],
        );

        assert!(markdown.contains("- 匹配数：3"));
        assert!(markdown.contains("2026-12-18T10:14:00Z` 至 `2026-12-18T10:15:00Z"));
        assert!(markdown.contains("- `ERROR`：1"));
        assert!(markdown.contains("- `INFO`：1"));
        assert!(markdown.contains("- `WARN`：1"));
        assert!(markdown.contains("**重点错误**"));
        assert!(markdown.contains("/var/log/api.log:42"));
        assert!(markdown.contains("/var/log/worker.log:7"));
        assert!(markdown.contains("无可用时间戳：1 条"));
        assert!(markdown.find("worker ready").unwrap() < markdown.find("handler failed").unwrap());
        assert!(markdown.contains("````text\n{\"timestamp\":\"2026-12-18T10:15:00Z\",\"level\":\"ERROR\",\"message\":\"handler failed with ``` marker\"}\n````"));
    }

    #[test]
    fn reports_empty_and_all_untimestamped_results_in_chinese() {
        let mut store = LogStore::new();
        let id = store.append_line("plain.log", 1, "unstructured line");

        let empty = render_incident_brief(&store.entries, &[usize::MAX]);
        assert!(empty.contains("匹配数：0"));
        assert!(empty.contains("没有匹配到任何日志记录。"));

        let untimestamped = render_incident_brief(&store.entries, &[id]);
        assert!(untimestamped.contains("匹配记录时间范围：暂无可用时间戳"));
        assert!(untimestamped.contains("无时间戳记录置后"));
        assert!(untimestamped.contains("级别计数"));
        assert!(untimestamped.contains("- `未知`：1"));
        assert!(untimestamped.contains("plain.log:1"));
    }
}
