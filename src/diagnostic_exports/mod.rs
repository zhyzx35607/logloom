use std::collections::{HashMap, HashSet};

use crate::{LogEntry, LogStore, SearchFilter};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticConditions {
    pub query: String,
    pub level: Option<String>,
    pub source: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub field: Option<String>,
    pub value: Option<String>,
    pub summary: Option<String>,
    pub untimestamped_only: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticExportEntry {
    pub source: String,
    pub line_number: usize,
    pub timestamp: Option<String>,
    pub service: Option<String>,
    pub raw: String,
    pub matched: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticExport {
    pub conditions: DiagnosticConditions,
    pub matched_count: usize,
    pub before: usize,
    pub after: usize,
    pub sources: Vec<String>,
    pub entries: Vec<DiagnosticExportEntry>,
}

pub fn build_diagnostic_export(
    store: &LogStore,
    filter: &SearchFilter,
    before: usize,
    after: usize,
) -> DiagnosticExport {
    build_diagnostic_export_from_ids(store, filter, store.search(filter), before, after)
}

pub fn build_diagnostic_export_from_ids(
    store: &LogStore,
    filter: &SearchFilter,
    matching_ids: Vec<usize>,
    before: usize,
    after: usize,
) -> DiagnosticExport {
    let matched_count = matching_ids.len();
    let matching_ids = matching_ids.into_iter().collect::<HashSet<_>>();
    let mut included = vec![false; store.entries.len()];
    let mut matched = vec![false; store.entries.len()];

    let entry_indexes = store
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.id, index))
        .collect::<HashMap<_, _>>();
    for (index, entry) in store.entries.iter().enumerate() {
        if matching_ids.contains(&entry.id) {
            matched[index] = true;
            for context_entry in store.context(entry.id, before, after) {
                if let Some(context_index) = entry_indexes.get(&context_entry.id) {
                    included[*context_index] = true;
                }
            }
        }
    }

    let entries = store
        .entries
        .iter()
        .enumerate()
        .filter(|(index, _)| included[*index])
        .map(|(index, entry)| DiagnosticExportEntry {
            source: entry.source.clone(),
            line_number: entry.line_number,
            timestamp: entry.timestamp.clone(),
            service: service_for_entry(entry),
            raw: entry.raw.clone(),
            matched: matched[index],
        })
        .collect::<Vec<_>>();
    let mut seen_sources = HashSet::new();
    let mut sources = Vec::new();
    for entry in &entries {
        if seen_sources.insert(entry.source.clone()) {
            sources.push(entry.source.clone());
        }
    }

    DiagnosticExport {
        conditions: DiagnosticConditions {
            query: filter.query.clone(),
            level: filter.level.clone(),
            source: filter.source.clone(),
            from: filter.from.clone(),
            to: filter.to.clone(),
            field: filter.field.clone(),
            value: filter.value.clone(),
            summary: None,
            untimestamped_only: false,
        },
        matched_count,
        before,
        after,
        sources,
        entries,
    }
}

pub fn render_markdown(export: &DiagnosticExport) -> String {
    let conditions = &export.conditions;
    let mut markdown = String::from("# Diagnostic Export\n\n## Conditions\n");
    markdown.push_str(&format!("- Query: {}\n", markdown_code(&conditions.query)));
    markdown.push_str(&format!(
        "- Level: {}\n",
        optional_markdown_code(conditions.level.as_deref())
    ));
    markdown.push_str(&format!(
        "- Source filter: {}\n",
        optional_markdown_code(conditions.source.as_deref())
    ));
    markdown.push_str(&format!(
        "- From: {}\n",
        optional_markdown_code(conditions.from.as_deref())
    ));
    markdown.push_str(&format!(
        "- To: {}\n",
        optional_markdown_code(conditions.to.as_deref())
    ));
    markdown.push_str(&format!(
        "- Field: {}\n",
        optional_markdown_code(conditions.field.as_deref())
    ));
    markdown.push_str(&format!(
        "- Value: {}\n",
        optional_markdown_code(conditions.value.as_deref())
    ));
    markdown.push_str(&format!(
        "- Exception summary: {}\n",
        optional_markdown_code(conditions.summary.as_deref())
    ));
    markdown.push_str(&format!(
        "- Untimestamped only: {}\n",
        if conditions.untimestamped_only {
            "yes"
        } else {
            "no"
        }
    ));
    markdown.push_str(&format!(
        "- Time range: {} to {}\n\n",
        optional_markdown_code(conditions.from.as_deref()),
        optional_markdown_code(conditions.to.as_deref())
    ));
    markdown.push_str("## Summary\n");
    markdown.push_str(&format!("- Matched lines: {}\n", export.matched_count));
    markdown.push_str(&format!(
        "- Context window: {} before, {} after\n",
        export.before, export.after
    ));
    markdown.push_str("- Source files: ");
    if export.sources.is_empty() {
        markdown.push_str("none\n");
    } else {
        markdown.push_str(
            &export
                .sources
                .iter()
                .map(|source| markdown_code(source))
                .collect::<Vec<_>>()
                .join(", "),
        );
        markdown.push('\n');
    }

    markdown.push_str("\n## Entries\n");
    for entry in &export.entries {
        let kind = if entry.matched { "MATCH" } else { "CONTEXT" };
        markdown.push_str(&format!(
            "\n### {kind} — {}:{}\n\n",
            markdown_code(&entry.source),
            entry.line_number
        ));
        markdown.push_str(&format!(
            "- Timestamp: {}\n",
            optional_markdown_code(entry.timestamp.as_deref())
        ));
        markdown.push_str(&format!(
            "- Service: {}\n\n",
            optional_markdown_code(entry.service.as_deref())
        ));
        markdown.push_str(&fenced_raw(&entry.raw));
        markdown.push('\n');
    }
    markdown
}

fn service_for_entry(entry: &LogEntry) -> Option<String> {
    entry
        .fields
        .iter()
        .filter(|(key, _)| {
            key.eq_ignore_ascii_case("service") || key.eq_ignore_ascii_case("service.name")
        })
        .map(|(_, value)| value.trim())
        .find(|value| !value.is_empty())
        .map(str::to_string)
}

fn optional_markdown_code(value: Option<&str>) -> String {
    value
        .map(markdown_code)
        .unwrap_or_else(|| "none".to_string())
}

fn markdown_code(value: &str) -> String {
    let longest_backtick_run = value
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let delimiter = "`".repeat(longest_backtick_run + 1);
    let padding = if value.starts_with('`') || value.ends_with('`') {
        " "
    } else {
        ""
    };
    format!("{delimiter}{padding}{value}{padding}{delimiter}")
}

fn fenced_raw(raw: &str) -> String {
    let longest_backtick_run = raw
        .split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0);
    let fence = "`".repeat(longest_backtick_run.max(2) + 1);
    format!("{fence}text\n{raw}\n{fence}")
}

#[cfg(test)]
mod tests {
    use super::{build_diagnostic_export, render_markdown};
    use crate::{LogStore, SearchFilter};

    #[test]
    fn merges_overlapping_windows_per_source_without_crossing_boundaries() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "INFO before");
        store.append_line("api.log", 2, "ERROR first failure");
        store.append_line("api.log", 3, "ERROR second failure");
        store.append_line("worker.log", 1, "INFO worker boundary");
        store.append_line("api.log", 4, "INFO after another source");

        let export = build_diagnostic_export(
            &store,
            &SearchFilter {
                query: "ERROR".to_string(),
                ..SearchFilter::default()
            },
            1,
            1,
        );

        assert_eq!(export.matched_count, 2);
        assert_eq!(export.sources, vec!["api.log"]);
        assert_eq!(
            export
                .entries
                .iter()
                .map(|entry| (entry.line_number, entry.raw.as_str(), entry.matched))
                .collect::<Vec<_>>(),
            vec![
                (1, "INFO before", false),
                (2, "ERROR first failure", true),
                (3, "ERROR second failure", true),
                (4, "INFO after another source", false),
            ]
        );
    }

    #[test]
    fn includes_context_when_entries_from_a_source_are_interleaved() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "INFO before");
        store.append_line("worker.log", 1, "INFO other source");
        store.append_line("api.log", 2, "ERROR failure");
        store.append_line("worker.log", 2, "INFO another source");
        store.append_line("api.log", 3, "INFO after");

        let export = build_diagnostic_export(
            &store,
            &SearchFilter {
                query: "ERROR".to_string(),
                ..SearchFilter::default()
            },
            1,
            1,
        );

        assert_eq!(
            export
                .entries
                .iter()
                .map(|entry| (entry.source.as_str(), entry.line_number, entry.matched))
                .collect::<Vec<_>>(),
            vec![
                ("api.log", 1, false),
                ("api.log", 2, true),
                ("api.log", 3, false),
            ]
        );
    }

    #[test]
    fn markdown_reports_filters_windows_sources_and_raw_lines() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "INFO ready");
        store.append_line(
            "api.log",
            2,
            "2026-12-13T00:00:00Z ERROR details contain ```",
        );

        let export = build_diagnostic_export(
            &store,
            &SearchFilter {
                query: "ERROR".to_string(),
                from: Some("2026-12-13".to_string()),
                ..SearchFilter::default()
            },
            1,
            0,
        );
        let markdown = render_markdown(&export);

        assert!(markdown.contains("Time range:"));
        assert!(markdown.contains("Matched lines: 1"));
        assert!(markdown.contains("Context window: 1 before, 0 after"));
        assert!(markdown.contains("`api.log`"));
        assert!(markdown.contains("### MATCH — `api.log`:2"));
        assert!(markdown.contains("2026-12-13T00:00:00Z ERROR details contain ```"));
        assert!(markdown.contains("### CONTEXT — `api.log`:1"));
    }

    #[test]
    fn export_entries_include_timestamp_and_service_metadata() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-15T10:00:00Z","service.name":"api","message":"ready"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"@timestamp":"2026-12-15T10:00:01Z","service":"worker","message":"ERROR failed"}"#,
        );
        store.append_line("api.log", 3, "INFO no metadata");

        let export = build_diagnostic_export(
            &store,
            &SearchFilter {
                query: "ERROR".to_string(),
                ..SearchFilter::default()
            },
            1,
            1,
        );

        assert_eq!(
            export
                .entries
                .iter()
                .map(|entry| (
                    entry.line_number,
                    entry.timestamp.as_deref(),
                    entry.service.as_deref(),
                    entry.raw.as_str(),
                    entry.matched,
                ))
                .collect::<Vec<_>>(),
            vec![
                (
                    1,
                    Some("2026-12-15T10:00:00Z"),
                    Some("api"),
                    r#"{"timestamp":"2026-12-15T10:00:00Z","service.name":"api","message":"ready"}"#,
                    false,
                ),
                (
                    2,
                    Some("2026-12-15T10:00:01Z"),
                    Some("worker"),
                    r#"{"@timestamp":"2026-12-15T10:00:01Z","service":"worker","message":"ERROR failed"}"#,
                    true,
                ),
                (3, None, None, "INFO no metadata", false),
            ]
        );

        let markdown = render_markdown(&export);
        assert!(markdown.contains("- Timestamp: `2026-12-15T10:00:01Z`"));
        assert!(markdown.contains("- Service: `worker`"));
        assert!(markdown.contains("- Timestamp: none"));
        assert!(markdown.contains("- Service: none"));
    }

    #[test]
    fn export_context_preserves_original_line_numbers() {
        let mut store = LogStore::new();
        store.append_line("api.log", 2, "INFO before gap");
        store.append_line("api.log", 7, "ERROR target");
        store.append_line("api.log", 100, "INFO after gap");

        let export = build_diagnostic_export(
            &store,
            &SearchFilter {
                query: "ERROR".to_string(),
                ..SearchFilter::default()
            },
            1,
            1,
        );

        assert_eq!(
            export
                .entries
                .iter()
                .map(|entry| entry.line_number)
                .collect::<Vec<_>>(),
            vec![2, 7, 100]
        );
    }
}
