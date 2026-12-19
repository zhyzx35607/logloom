//! Time-window results with source-line context around every matching entry.

use crate::time_navigation::{at_or_after, at_or_before, parse_timestamp};
use crate::LogEntry;
use serde::Serialize;
use std::collections::BTreeMap;

/// A log entry included in a time-window report.
#[derive(Clone, Debug, Serialize)]
pub struct TimeWindowContextEntry {
    pub timestamp: Option<String>,
    pub source: String,
    pub line_number: usize,
    pub raw: String,
    pub matched: bool,
}

/// Matching entries and source-line neighbors for a requested time interval.
#[derive(Clone, Debug, Serialize)]
pub struct TimeWindowContextReport {
    pub from: String,
    pub to: String,
    pub before: usize,
    pub after: usize,
    pub matched_count: usize,
    pub entries: Vec<TimeWindowContextEntry>,
}

/// Build a time-window report and include neighboring source lines around matches.
pub fn build_time_window_context(
    entries: &[LogEntry],
    from: &str,
    to: &str,
    before: usize,
    after: usize,
) -> Result<TimeWindowContextReport, String> {
    if parse_timestamp(from).is_none() {
        return Err(format!("无效的起始时间：{from}"));
    }
    if parse_timestamp(to).is_none() {
        return Err(format!("无效的结束时间：{to}"));
    }
    if !at_or_before(from, to) {
        return Err(format!("起始时间晚于结束时间：{from} 至 {to}"));
    }

    let mut matched = vec![false; entries.len()];
    let mut matched_count = 0;
    for (index, entry) in entries.iter().enumerate() {
        let Some(timestamp) = entry.timestamp.as_deref() else {
            continue;
        };
        if at_or_after(timestamp, from) && at_or_before(timestamp, to) {
            matched[index] = true;
            matched_count += 1;
        }
    }

    let mut source_lines = BTreeMap::<(String, u64), Vec<usize>>::new();
    for (index, entry) in entries.iter().enumerate() {
        source_lines
            .entry((entry.source.clone(), entry.file_generation))
            .or_default()
            .push(index);
    }

    let mut included = matched.clone();
    for line_indices in source_lines.values_mut() {
        line_indices.sort_by_key(|index| (entries[*index].line_number, entries[*index].id));
        for (position, index) in line_indices.iter().copied().enumerate() {
            if !matched[index] {
                continue;
            }
            let start = position.saturating_sub(before);
            let end = position
                .saturating_add(after)
                .saturating_add(1)
                .min(line_indices.len());
            for neighbor in &line_indices[start..end] {
                included[*neighbor] = true;
            }
        }
    }

    let mut selected = entries
        .iter()
        .enumerate()
        .filter(|(index, _)| included[*index])
        .map(|(index, entry)| (index, entry.timestamp.as_deref().and_then(parse_timestamp)))
        .collect::<Vec<_>>();
    selected.sort_by(|(left_index, left_time), (right_index, right_time)| {
        match (left_time, right_time) {
            (Some(left), Some(right)) => left.total_cmp(right),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
        .then_with(|| {
            if left_time == right_time {
                left_index.cmp(right_index)
            } else {
                std::cmp::Ordering::Equal
            }
        })
    });

    let report_entries = selected
        .into_iter()
        .map(|(index, _)| {
            let entry = &entries[index];
            TimeWindowContextEntry {
                timestamp: entry.timestamp.clone(),
                source: entry.source.clone(),
                line_number: entry.line_number,
                raw: entry.raw.clone(),
                matched: matched[index],
            }
        })
        .collect();

    Ok(TimeWindowContextReport {
        from: from.to_string(),
        to: to.to_string(),
        before,
        after,
        matched_count,
        entries: report_entries,
    })
}

/// Render a time-window context report as a Markdown table.
pub fn render_time_window_context_markdown(report: &TimeWindowContextReport) -> String {
    let mut markdown = String::new();
    markdown.push_str("# 时间窗口上下文\n\n");
    markdown.push_str(&format!("- 时间范围：{} 至 {}\n", report.from, report.to));
    markdown.push_str(&format!("- 命中记录：{}\n", report.matched_count));
    markdown.push_str(&format!(
        "- 前后上下文：{} 行 / {} 行\n\n",
        report.before, report.after
    ));
    markdown.push_str("| 时间 | 来源 | 行号 | 类型 | 原始日志 |\n");
    markdown.push_str("| --- | --- | ---: | --- | --- |\n");
    if report.entries.is_empty() {
        markdown.push_str("| — | — | — | — | 时间范围内没有匹配记录 |\n");
        return markdown;
    }

    for entry in &report.entries {
        let timestamp = entry.timestamp.as_deref().unwrap_or("未知");
        let kind = if entry.matched { "命中" } else { "上下文" };
        markdown.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            escape_markdown_cell(timestamp),
            escape_markdown_cell(&entry.source),
            entry.line_number,
            kind,
            escape_markdown_cell(&entry.raw),
        ));
    }
    markdown
}

fn escape_markdown_cell(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace('\r', "")
        .replace('\n', "<br>")
}

#[cfg(test)]
mod tests {
    use super::{build_time_window_context, render_time_window_context_markdown};
    use crate::LogStore;

    #[test]
    fn includes_inclusive_time_matches_and_neighbors_once() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2025-04-01T09:59:00Z","message":"before"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2025-04-01T10:00:00Z","message":"first"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2025-04-01T10:00:30Z","message":"second"}"#,
        );
        store.append_line("api.log", 4, "no timestamp after");
        store.append_line(
            "other.log",
            1,
            r#"{"timestamp":"2025-04-01T10:00:15Z","message":"other source"}"#,
        );

        let report = build_time_window_context(
            &store.entries,
            "2025-04-01T10:00:00Z",
            "2025-04-01T10:00:30Z",
            1,
            1,
        )
        .unwrap();

        assert_eq!(report.matched_count, 3);
        let lines = report
            .entries
            .iter()
            .map(|entry| (entry.source.as_str(), entry.line_number, entry.matched))
            .collect::<Vec<_>>();
        assert_eq!(
            lines,
            vec![
                ("api.log", 1, false),
                ("api.log", 2, true),
                ("other.log", 1, true),
                ("api.log", 3, true),
                ("api.log", 4, false),
            ]
        );
    }

    #[test]
    fn neighbors_do_not_cross_file_generations_and_zero_context_is_valid() {
        let mut store = LogStore::new();
        store.append_line_in_generation("api.log", 1, 1, "old generation");
        store.append_line_in_generation(
            "api.log",
            1,
            2,
            r#"{"timestamp":"2025-04-01T10:00:00Z","message":"match"}"#,
        );

        let report =
            build_time_window_context(&store.entries, "2025-04-01", "2025-04-01", 1, 0).unwrap();
        assert_eq!(report.entries.len(), 1);
        assert_eq!(report.entries[0].line_number, 1);
        assert!(report.entries[0].matched);
    }

    #[test]
    fn validates_bounds_and_returns_empty_report_without_matches() {
        let store = LogStore::new();
        assert!(
            build_time_window_context(&store.entries, "bad", "2025-04-01", 0, 0)
                .unwrap_err()
                .contains("起始时间")
        );
        assert!(
            build_time_window_context(&store.entries, "2025-04-02", "2025-04-01", 0, 0)
                .unwrap_err()
                .contains("晚于")
        );
        let empty =
            build_time_window_context(&store.entries, "2025-04-01", "2025-04-01", 0, 0).unwrap();
        assert_eq!(empty.matched_count, 0);
        assert!(empty.entries.is_empty());
        assert!(render_time_window_context_markdown(&empty).contains("没有匹配记录"));
    }

    #[test]
    fn untimestamped_context_has_stable_input_order_and_markdown_escapes_cells() {
        let mut store = LogStore::new();
        store.append_line("service|a.log", 1, "unknown first");
        store.append_line(
            "service|a.log",
            2,
            r#"{"timestamp":"2025-04-01T10:00:00Z","message":"matched | line"}"#,
        );
        store.append_line("service|a.log", 3, "unknown last");
        let report = build_time_window_context(
            &store.entries,
            "2025-04-01T10:00:00Z",
            "2025-04-01T10:00:00Z",
            1,
            1,
        )
        .unwrap();

        assert_eq!(report.entries[1].raw, "unknown first");
        assert_eq!(report.entries[2].raw, "unknown last");
        let markdown = render_time_window_context_markdown(&report);
        assert!(markdown.contains("service\\|a.log"));
        assert!(markdown.contains("matched \\| line"));
    }
}
