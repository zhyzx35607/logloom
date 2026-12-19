use std::collections::{HashMap, HashSet};

use crate::{LogEntry, LogStore, SearchFilter};

pub const SHARE_WARNING: &str = "日志可能含敏感信息，未自动脱敏，请在分享前检查。";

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
    pub error_level: Option<String>,
    pub error_message: Option<String>,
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

    let matched_count = matched.iter().filter(|matched| **matched).count();
    let mut selected_entries = store
        .entries
        .iter()
        .enumerate()
        .filter(|(index, _)| included[*index])
        .collect::<Vec<_>>();
    let mut source_order = HashMap::new();
    for (_, entry) in &selected_entries {
        let position = source_order.len();
        source_order
            .entry(entry.source.as_str())
            .or_insert(position);
    }
    selected_entries.sort_by_key(|(_, entry)| {
        (
            source_order[entry.source.as_str()],
            entry.file_generation,
            entry.line_number,
            entry.id,
        )
    });
    let entries = selected_entries
        .into_iter()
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
            error_level: None,
            error_message: None,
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
    let source_names = source_names(export);
    let source_filter = conditions
        .source
        .as_deref()
        .map(|source| source_names[source].as_str());
    let mut markdown = format!("# 日志诊断片段\n\n{SHARE_WARNING}\n\n## 筛选条件\n\n");
    markdown.push_str(&format!(
        "- 查询 {}\n",
        optional_markdown_code(Some(&conditions.query))
    ));
    markdown.push_str(&format!(
        "- 级别 {}\n",
        optional_markdown_code(conditions.level.as_deref())
    ));
    markdown.push_str(&format!(
        "- 来源筛选 {}\n",
        optional_markdown_code(source_filter)
    ));
    markdown.push_str(&format!(
        "- 起始时间 {}\n",
        optional_markdown_code(conditions.from.as_deref())
    ));
    markdown.push_str(&format!(
        "- 结束时间 {}\n",
        optional_markdown_code(conditions.to.as_deref())
    ));
    markdown.push_str(&format!(
        "- 字段 {}\n",
        optional_markdown_code(conditions.field.as_deref())
    ));
    markdown.push_str(&format!(
        "- 字段值 {}\n",
        optional_markdown_code(conditions.value.as_deref())
    ));
    markdown.push_str(&format!(
        "- 异常摘要 {}\n",
        optional_markdown_code(conditions.summary.as_deref())
    ));
    markdown.push_str(&format!(
        "- 错误分组级别 {}\n",
        optional_markdown_code(conditions.error_level.as_deref())
    ));
    markdown.push_str(&format!(
        "- 错误分组消息 {}\n",
        optional_markdown_code(conditions.error_message.as_deref())
    ));
    markdown.push_str(&format!(
        "- 仅无时间戳 {}\n",
        if conditions.untimestamped_only {
            "是"
        } else {
            "否"
        }
    ));
    markdown.push_str("\n## 摘要\n\n");
    markdown.push_str(&format!("- 命中行数 {}\n", export.matched_count));
    markdown.push_str(&format!(
        "- 上下文窗口 前 {} 行，后 {} 行\n",
        export.before, export.after
    ));
    markdown.push_str("- 来源文件 ");
    if export.sources.is_empty() {
        markdown.push_str("无\n");
    } else {
        markdown.push_str(
            &export
                .sources
                .iter()
                .map(|source| markdown_code(&source_names[source.as_str()]))
                .collect::<Vec<_>>()
                .join("、"),
        );
        markdown.push('\n');
    }

    markdown.push_str("\n## 日志片段\n");
    if export.entries.is_empty() {
        markdown.push_str("\n没有匹配的日志。\n");
    }
    let mut groups = Vec::<(&str, Vec<&DiagnosticExportEntry>)>::new();
    let mut group_indexes = HashMap::new();
    for entry in &export.entries {
        let next_index = groups.len();
        let index = *group_indexes
            .entry(entry.source.as_str())
            .or_insert(next_index);
        if index == groups.len() {
            groups.push((&entry.source, Vec::new()));
        }
        groups[index].1.push(entry);
    }
    for (source, entries) in groups {
        let source = markdown_code(&source_names[source]);
        markdown.push_str(&format!("\n### 来源 {source}\n"));
        for entry in entries {
            let kind = if entry.matched { "命中" } else { "上下文" };
            markdown.push_str(&format!(
                "\n#### {kind} — {source}:{}\n\n",
                entry.line_number
            ));
            markdown.push_str(&format!(
                "- 时间戳 {}\n",
                optional_markdown_code(entry.timestamp.as_deref())
            ));
            markdown.push_str(&format!(
                "- 服务 {}\n\n",
                optional_markdown_code(entry.service.as_deref())
            ));
            markdown.push_str(&fenced_raw(&entry.raw));
            markdown.push('\n');
        }
    }
    markdown
}

fn source_names(export: &DiagnosticExport) -> HashMap<&str, String> {
    let mut names = HashMap::new();
    let mut used_names = HashSet::new();
    for source in export
        .sources
        .iter()
        .chain(export.entries.iter().map(|entry| &entry.source))
        .chain(export.conditions.source.iter())
    {
        if names.contains_key(source.as_str()) {
            continue;
        }
        let base_name = safe_source_name(source);
        let mut name = base_name.clone();
        let mut suffix = 2;
        while !used_names.insert(name.clone()) {
            name = format!("{base_name}（{suffix}）");
            suffix += 1;
        }
        names.insert(source.as_str(), name);
    }
    names
}

fn safe_source_name(source: &str) -> String {
    let has_drive =
        source.as_bytes().get(1) == Some(&b':') && source.as_bytes()[0].is_ascii_alphabetic();
    let name = if source.starts_with(['/', '\\']) || has_drive {
        source
            .rsplit(['/', '\\'])
            .find(|part| !part.is_empty())
            .unwrap_or("")
    } else {
        source
    };
    let name = name
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    if name.trim().is_empty() {
        "未知来源".to_string()
    } else {
        name.trim().to_string()
    }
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
        .filter(|value| !value.is_empty())
        .map(markdown_code)
        .unwrap_or_else(|| "无".to_string())
}

fn markdown_code(value: &str) -> String {
    let value = value.replace(['\r', '\n'], " ");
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

        assert!(markdown.contains("起始时间 `2026-12-13`"));
        assert!(markdown.contains("- 命中行数 1"));
        assert!(markdown.contains("- 上下文窗口 前 1 行，后 0 行"));
        assert!(markdown.contains("`api.log`"));
        assert!(markdown.contains("#### 命中 — `api.log`:2"));
        assert!(markdown.contains("2026-12-13T00:00:00Z ERROR details contain ```"));
        assert!(markdown.contains("#### 上下文 — `api.log`:1"));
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
        assert!(markdown.contains("- 时间戳 `2026-12-15T10:00:01Z`"));
        assert!(markdown.contains("- 服务 `worker`"));
        assert!(markdown.contains("- 时间戳 无"));
        assert!(markdown.contains("- 服务 无"));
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

    #[test]
    fn ignores_duplicate_and_unknown_matching_ids() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "INFO before");
        store.append_line("api.log", 2, "ERROR target");
        store.append_line("api.log", 3, "INFO after");

        let export = super::build_diagnostic_export_from_ids(
            &store,
            &SearchFilter::default(),
            vec![1, 1, 999],
            0,
            0,
        );

        assert_eq!(export.matched_count, 1);
        assert_eq!(export.entries.len(), 1);
        assert!(export.entries[0].matched);
    }

    #[test]
    fn renders_safe_source_names_and_empty_reports() {
        let mut store = LogStore::new();
        store.append_line("/var/log/api.log", 4, "ERROR absolute");
        store.append_line("/other/api.log", 9, "ERROR second");
        let filter = SearchFilter {
            query: "ERROR".to_string(),
            ..SearchFilter::default()
        };

        let markdown = render_markdown(&build_diagnostic_export(&store, &filter, 0, 0));
        assert!(markdown.contains("### 来源 `api.log`"));
        assert!(markdown.contains("### 来源 `api.log（2）`"));
        assert!(!markdown.contains("/var/log/"));
        assert!(!markdown.contains("/other/"));

        let empty = render_markdown(&build_diagnostic_export(
            &store,
            &SearchFilter {
                query: "missing".to_string(),
                ..SearchFilter::default()
            },
            0,
            0,
        ));
        assert!(empty.contains("没有匹配的日志。"));
    }

    #[test]
    fn keeps_file_generations_separate_when_building_context() {
        let mut store = LogStore::new();
        store.append_line_in_generation("api.log", 1, 1, "INFO generation one");
        store.append_line_in_generation("api.log", 2, 1, "ERROR generation one");
        store.append_line_in_generation("api.log", 1, 2, "INFO generation two");
        store.append_line_in_generation("api.log", 2, 2, "ERROR generation two");

        let export = build_diagnostic_export(
            &store,
            &SearchFilter {
                query: "ERROR".to_string(),
                ..SearchFilter::default()
            },
            1,
            0,
        );

        assert_eq!(export.matched_count, 2);
        assert_eq!(export.entries.len(), 4);
        assert_eq!(
            export
                .entries
                .iter()
                .map(|entry| entry.raw.as_str())
                .collect::<Vec<_>>(),
            vec![
                "INFO generation one",
                "ERROR generation one",
                "INFO generation two",
                "ERROR generation two",
            ]
        );
    }
}
