//! Group repeated error-level log entries by normalized exception and message.

use crate::LogEntry;
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use crate::time_navigation::{at_or_after, at_or_before, parse_timestamp};

const ERROR_EXPORT_STYLES: &str = r#"
:root {
  color-scheme: light;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans SC", sans-serif;
  color: #172033;
  background: #f3f6fb;
  font-synthesis: none;
  text-rendering: optimizeLegibility;
}
* { box-sizing: border-box; }
body { margin: 0; line-height: 1.6; }
.page { width: min(100% - 32px, 1024px); margin: 40px auto; }
header, .filters, .group, .summary > div {
  border: 1px solid #dce3ed;
  border-radius: 12px;
  background: #fff;
}
body > main > header { padding: 28px 32px; }
.eyebrow { margin: 0 0 8px; color: #52647d; font-size: .82rem; letter-spacing: .08em; }
h1, h2, h3, p { margin-top: 0; }
h1 { margin-bottom: 8px; font-size: clamp(1.6rem, 5vw, 2.2rem); }
.notice { margin: 0; color: #52647d; }
.summary { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; margin: 18px 0; }
.summary > div { display: grid; gap: 2px; padding: 16px 20px; }
.summary strong { font-size: 1.6rem; }
.summary span, .sample-meta, .fingerprint { color: #52647d; }
.filters { padding: 20px 24px; }
h2 { margin-bottom: 12px; font-size: 1.15rem; }
dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: 6px 16px; margin: 0; }
dt { color: #52647d; }
dd { min-width: 0; margin: 0; overflow-wrap: anywhere; }
.groups { margin-top: 28px; }
.group { margin: 14px 0; padding: 22px 24px; }
.group-heading { display: flex; align-items: center; gap: 10px; }
.level { border-radius: 999px; padding: 2px 10px; color: #8d2020; background: #fff0f0; font-size: .82rem; font-weight: 700; }
.count { color: #52647d; }
.group h3 { margin: 12px 0 4px; font-size: 1.1rem; }
.message { margin-bottom: 8px; overflow-wrap: anywhere; }
.fingerprint { margin-bottom: 16px; font-size: .9rem; overflow-wrap: anywhere; }
code { white-space: pre-wrap; overflow-wrap: anywhere; }
.locations { margin-bottom: 16px; }
details { border-top: 1px solid #e8edf4; padding-top: 12px; }
summary { cursor: pointer; font-weight: 600; }
.samples { padding-left: 24px; }
.samples li { padding: 8px 0; }
.samples p { margin: 3px 0 0; overflow-wrap: anywhere; white-space: pre-wrap; }
.empty { border-radius: 10px; padding: 20px; color: #52647d; background: #fff; }
@media (max-width: 600px) {
  .page { width: min(100% - 20px, 1024px); margin: 16px auto; }
  body > main > header, .group { padding: 20px; }
  .summary { grid-template-columns: 1fr; }
  .filters { padding: 18px; }
  dl { grid-template-columns: 1fr; gap: 2px; }
  dd { margin-bottom: 8px; }
}
"#;

#[derive(Clone, Debug, Serialize)]
pub struct ErrorGroup {
    pub level: String,
    pub error_type: String,
    pub message: String,
    /// 分组身份使用的小写错误类型。
    #[serde(skip)]
    pub normalized_type: String,
    /// 分组身份使用的规范化消息正文。
    #[serde(skip)]
    pub normalized_body: String,
    pub normalized_message: String,
    pub count: usize,
    pub first_id: usize,
    pub last_id: usize,
    pub first_timestamp: Option<String>,
    pub last_timestamp: Option<String>,
    /// The service represented by this group when every entry has one service.
    /// A group containing entries from multiple services has `None` here and
    /// exposes all values through [`ErrorGroup::services`].
    pub service: Option<String>,
    /// Distinct service values in entry order. This keeps cross-service groups
    /// useful while preserving a compact singular `service` field for filtered
    /// reports.
    pub services: Vec<String>,
    pub first_source: String,
    pub first_line_number: usize,
    pub last_source: String,
    pub last_line_number: usize,
    pub entries: Vec<LogEntry>,
}

/// Filters applied before error fingerprints are grouped.
///
/// Time bounds use the same inclusive semantics as [`crate::LogStore::search`].
/// A service is read from either a `service` or `service.name` JSON field and
/// compared case-insensitively.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorGroupFilter {
    pub source: Option<String>,
    pub service: Option<String>,
    pub level: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// A sanitized, shareable error summary that never includes raw log entries.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorGroupExport {
    pub filter: ErrorGroupExportFilter,
    pub total: usize,
    pub total_groups: usize,
    pub total_entries: usize,
    pub groups: Vec<ErrorGroupExportGroup>,
}

/// Filter conditions recorded with an exported error summary.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorGroupExportFilter {
    pub source: Option<String>,
    pub service: Option<String>,
    pub level: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
}

/// Group aggregates and up to three sanitized example rows.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorGroupExportGroup {
    pub level: String,
    pub error_type: String,
    pub message: String,
    pub normalized_message: String,
    pub count: usize,
    pub first_id: usize,
    pub last_id: usize,
    pub first_timestamp: Option<String>,
    pub last_timestamp: Option<String>,
    pub service: Option<String>,
    pub services: Vec<String>,
    pub first_source: String,
    pub first_line_number: usize,
    pub last_source: String,
    pub last_line_number: usize,
    pub samples: Vec<ErrorGroupExportSample>,
}

/// A safe sample row that deliberately omits raw records and parsed fields.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorGroupExportSample {
    pub id: usize,
    pub source: String,
    pub line_number: usize,
    pub timestamp: Option<String>,
    pub level: Option<String>,
    pub message: String,
}

/// A filtered error summary suitable for JSON responses and CLI exports.
#[derive(Clone, Debug, Serialize)]
pub struct ErrorGroupReport {
    /// Number of fingerprints in `groups`, retained for API responses that use
    /// the existing `{"total": ..., "groups": ...}` shape.
    pub total: usize,
    pub total_groups: usize,
    /// Number of error entries contributing to all groups.
    pub total_entries: usize,
    pub groups: Vec<ErrorGroup>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ErrorMessageRanking {
    pub message: String,
    pub count: usize,
    pub first_timestamp: Option<String>,
    pub last_timestamp: Option<String>,
    pub entries: Vec<LogEntry>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ErrorMessageRankingReport {
    pub total: usize,
    pub total_entries: usize,
    pub rankings: Vec<ErrorMessageRanking>,
}

#[derive(Default)]
struct Group {
    entries: Vec<LogEntry>,
}

pub fn error_groups(entries: &[LogEntry], source: Option<&str>) -> Vec<ErrorGroup> {
    let entries = entries
        .iter()
        .filter(|entry| source.is_none_or(|source| entry.source == source))
        .cloned()
        .collect::<Vec<_>>();
    build_error_groups(&entries)
}

/// Return error entries matching `filter` in their original order.
///
/// Filtering occurs before grouping so that counts and first/last locations
/// describe exactly the selected time window, level, and service.
pub fn filter_error_entries(entries: &[LogEntry], filter: &ErrorGroupFilter) -> Vec<LogEntry> {
    entries
        .iter()
        .filter(|entry| matches_error_filter(entry, filter))
        .cloned()
        .collect()
}

/// Group error entries after applying a time, level, source, and service filter.
pub fn error_groups_with_filter(
    entries: &[LogEntry],
    filter: &ErrorGroupFilter,
) -> Vec<ErrorGroup> {
    let filtered = filter_error_entries(entries, filter);
    build_error_groups(&filtered)
}

/// Build a filtered error summary with aggregate counts and source locations.
pub fn error_group_report(entries: &[LogEntry], filter: &ErrorGroupFilter) -> ErrorGroupReport {
    let groups = error_groups_with_filter(entries, filter);
    let total_entries = groups.iter().map(|group| group.count).sum();
    let total_groups = groups.len();
    ErrorGroupReport {
        total: total_groups,
        total_groups,
        total_entries,
        groups,
    }
}

pub fn error_message_ranking_report(
    entries: &[LogEntry],
    filter: &ErrorGroupFilter,
) -> ErrorMessageRankingReport {
    let mut grouped = BTreeMap::<String, Vec<LogEntry>>::new();
    for entry in filter_error_entries(entries, filter) {
        grouped
            .entry(entry.message.clone())
            .or_default()
            .push(entry);
    }

    let mut rankings = grouped
        .into_iter()
        .map(|(message, entries)| ErrorMessageRanking {
            count: entries.len(),
            first_timestamp: timestamp_extreme(&entries, true),
            last_timestamp: timestamp_extreme(&entries, false),
            message,
            entries,
        })
        .collect::<Vec<_>>();
    rankings.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.message.cmp(&right.message))
    });
    let total = rankings.len();
    let total_entries = rankings.iter().map(|ranking| ranking.count).sum();

    ErrorMessageRankingReport {
        total,
        total_entries,
        rankings,
    }
}

/// Build a shareable report with sensitive text masked and no raw log content.
pub fn error_group_export(entries: &[LogEntry], filter: &ErrorGroupFilter) -> ErrorGroupExport {
    let report = error_group_report(entries, filter);
    ErrorGroupExport {
        filter: ErrorGroupExportFilter {
            source: filter.source.as_deref().map(safe_source_name),
            service: filter.service.as_deref().map(sanitize_export_text),
            level: filter.level.as_deref().map(sanitize_export_text),
            from: filter.from.as_deref().map(sanitize_export_text),
            to: filter.to.as_deref().map(sanitize_export_text),
        },
        total: report.total,
        total_groups: report.total_groups,
        total_entries: report.total_entries,
        groups: report
            .groups
            .iter()
            .map(|group| ErrorGroupExportGroup {
                level: sanitize_export_text(&group.level),
                error_type: sanitize_export_text(&group.error_type),
                message: sanitize_export_text(&group.message),
                normalized_message: sanitize_export_text(&group.normalized_message),
                count: group.count,
                first_id: group.first_id,
                last_id: group.last_id,
                first_timestamp: group.first_timestamp.as_deref().map(sanitize_export_text),
                last_timestamp: group.last_timestamp.as_deref().map(sanitize_export_text),
                service: group.service.as_deref().map(sanitize_export_text),
                services: group
                    .services
                    .iter()
                    .map(|service| sanitize_export_text(service))
                    .collect(),
                first_source: safe_source_name(&group.first_source),
                first_line_number: group.first_line_number,
                last_source: safe_source_name(&group.last_source),
                last_line_number: group.last_line_number,
                samples: group
                    .entries
                    .iter()
                    .take(3)
                    .map(|entry| ErrorGroupExportSample {
                        id: entry.id,
                        source: safe_source_name(&entry.source),
                        line_number: entry.line_number,
                        timestamp: entry.timestamp.as_deref().map(sanitize_export_text),
                        level: entry.level.as_deref().map(sanitize_export_text),
                        message: sanitize_export_text(&entry.message),
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// Render a self-contained Chinese HTML report from sanitized export data.
pub fn render_error_group_export_html(export: &ErrorGroupExport) -> String {
    let mut html = String::from(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>错误分组共享报告</title><style>",
    );
    html.push_str(ERROR_EXPORT_STYLES);
    html.push_str("</style></head><body><main class=\"page\"><header><p class=\"eyebrow\">LOGLOOM · 安全共享报告</p><h1>错误分组报告</h1><p class=\"notice\">报告仅包含聚合信息和脱敏样例，不含原始日志行。</p></header><section class=\"summary\" aria-label=\"汇总\"><div><strong>");
    html.push_str(&export.total_groups.to_string());
    html.push_str("</strong><span>个错误分组</span></div><div><strong>");
    html.push_str(&export.total_entries.to_string());
    html.push_str("</strong><span>条错误记录</span></div></section><section class=\"filters\"><h2>筛选条件</h2><dl>");
    render_filter(&mut html, "来源", export.filter.source.as_deref());
    render_filter(&mut html, "服务", export.filter.service.as_deref());
    render_filter(&mut html, "级别", export.filter.level.as_deref());
    render_filter(&mut html, "开始时间", export.filter.from.as_deref());
    render_filter(&mut html, "结束时间", export.filter.to.as_deref());
    html.push_str("</dl></section><section class=\"groups\"><h2>错误分组</h2>");
    if export.groups.is_empty() {
        html.push_str("<p class=\"empty\">当前筛选条件下没有匹配的错误记录。</p>");
    }
    for group in &export.groups {
        html.push_str(
            "<article class=\"group\"><header><div class=\"group-heading\"><span class=\"level\">",
        );
        push_safe_html_text(&mut html, &group.level);
        html.push_str("</span><strong class=\"count\">");
        html.push_str(&group.count.to_string());
        html.push_str(" 条</strong></div><h3>");
        push_safe_html_text(&mut html, &group.error_type);
        html.push_str("</h3><p class=\"message\">");
        push_safe_html_text(&mut html, &group.message);
        html.push_str("</p><p class=\"fingerprint\">规范化特征：<code>");
        push_safe_html_text(&mut html, &group.normalized_message);
        html.push_str("</code></p></header><dl class=\"locations\"><dt>首次出现</dt><dd>");
        push_safe_html_text(&mut html, &group.first_source);
        html.push_str("：第 ");
        html.push_str(&group.first_line_number.to_string());
        html.push_str(" 行");
        if let Some(timestamp) = &group.first_timestamp {
            html.push_str(" · ");
            push_safe_html_text(&mut html, timestamp);
        }
        html.push_str("</dd><dt>最近出现</dt><dd>");
        push_safe_html_text(&mut html, &group.last_source);
        html.push_str("：第 ");
        html.push_str(&group.last_line_number.to_string());
        html.push_str(" 行");
        if let Some(timestamp) = &group.last_timestamp {
            html.push_str(" · ");
            push_safe_html_text(&mut html, timestamp);
        }
        html.push_str("</dd>");
        if !group.services.is_empty() {
            html.push_str("<dt>服务</dt><dd>");
            for (index, service) in group.services.iter().enumerate() {
                if index > 0 {
                    html.push('、');
                }
                push_safe_html_text(&mut html, service);
            }
            html.push_str("</dd>");
        }
        html.push_str("</dl><details><summary>查看安全样例（");
        html.push_str(&group.samples.len().to_string());
        html.push_str(" 条）</summary><ol class=\"samples\">");
        for sample in &group.samples {
            html.push_str("<li><div class=\"sample-meta\">");
            push_safe_html_text(&mut html, sample.timestamp.as_deref().unwrap_or("时间未知"));
            html.push_str(" · ");
            push_safe_html_text(&mut html, &sample.source);
            html.push_str("：第 ");
            html.push_str(&sample.line_number.to_string());
            html.push_str(" 行</div><p>");
            push_safe_html_text(&mut html, &sample.message);
            html.push_str("</p></li>");
        }
        html.push_str("</ol></details></article>");
    }
    html.push_str("</section></main></body></html>");
    html
}

fn render_filter(html: &mut String, label: &str, value: Option<&str>) {
    html.push_str("<dt>");
    html.push_str(label);
    html.push_str("</dt><dd>");
    match value.filter(|value| !value.trim().is_empty()) {
        Some(value) => push_safe_html_text(html, value),
        None => html.push_str("未指定"),
    }
    html.push_str("</dd>");
}

fn push_safe_html_text(html: &mut String, text: &str) {
    html.push_str(&escape_html(&sanitize_export_text(text)));
}

fn safe_source_name(source: &str) -> String {
    let filename = source
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or("（未知来源）");
    sanitize_export_text(filename)
}

fn sanitize_export_text(text: &str) -> String {
    let mut sanitized = quoted_credential_regex()
        .replace_all(text, "$1[REDACTED]$3")
        .into_owned();
    sanitized = single_quoted_credential_regex()
        .replace_all(&sanitized, "$1[REDACTED]$3")
        .into_owned();
    sanitized = unquoted_credential_regex()
        .replace_all(&sanitized, "$1[REDACTED]")
        .into_owned();
    sanitized = bearer_credential_regex()
        .replace_all(&sanitized, "Bearer [REDACTED]")
        .into_owned();
    sanitized = email_regex()
        .replace_all(&sanitized, "[REDACTED_EMAIL]")
        .into_owned();
    ipv4_regex()
        .replace_all(&sanitized, |captures: &regex::Captures<'_>| {
            let address = captures.get(0).expect("IPv4 match exists").as_str();
            if address
                .split('.')
                .all(|octet| octet.parse::<u16>().is_ok_and(|value| value <= 255))
            {
                "[REDACTED_IP]".to_string()
            } else {
                address.to_string()
            }
        })
        .into_owned()
}

fn quoted_credential_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"(?i)(\b(?:password|passwd|pwd|token|access[ _-]?token|refresh[ _-]?token|api[ _-]?key|apikey|secret[ _-]?key)\b["']?\s*[:=]\s*")([^"]*)(")"#)
            .expect("valid quoted credential regex")
    })
}

fn single_quoted_credential_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"(?i)(\b(?:password|passwd|pwd|token|access[ _-]?token|refresh[ _-]?token|api[ _-]?key|apikey|secret[ _-]?key)\b[\"']?\s*[:=]\s*')([^']*)(')"#)
            .expect("valid single-quoted credential regex")
    })
}

fn unquoted_credential_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r#"(?i)(\b(?:password|passwd|pwd|token|access[ _-]?token|refresh[ _-]?token|api[ _-]?key|apikey|secret[ _-]?key)\b[\"']?\s*[:=]\s*[\"']?)[^\s,;}&\"']+"#)
            .expect("valid unquoted credential regex")
    })
}

fn bearer_credential_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"(?i)\bBearer(?:\s*:\s*|\s+)[A-Za-z0-9._~+/=-]+")
            .expect("valid bearer credential regex")
    })
}

fn email_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"(?i)\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b").expect("valid email regex")
    })
}

fn ipv4_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"\b(?:\d{1,3}\.){3}\d{1,3}\b").expect("valid IPv4 regex"))
}

fn escape_html(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            '\r' => escaped.push_str("&#13;"),
            character if character.is_control() && !matches!(character, '\n' | '\r' | '\t') => {
                use std::fmt::Write;
                write!(escaped, "&#{};", character as u32)
                    .expect("writing to a String cannot fail");
            }
            character => escaped.push(character),
        }
    }
    escaped
}

fn build_error_groups(entries: &[LogEntry]) -> Vec<ErrorGroup> {
    let mut groups = BTreeMap::<(String, String, String), Group>::new();

    for entry in entries
        .iter()
        .filter(|entry| entry.level.as_deref().is_some_and(is_error_level))
    {
        let level = entry
            .level
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        let (error_type, message_body) = error_type_and_body(entry);
        let normalized_body = normalize_message(&message_body);
        let normalized_type = error_type.to_ascii_lowercase();
        let group = groups
            .entry((level, normalized_type, normalized_body))
            .or_default();
        group.entries.push(entry.clone());
    }

    let mut groups = groups
        .into_iter()
        .map(|((level, normalized_type, normalized_body), mut group)| {
            group.entries.sort_by_key(|entry| entry.id);
            let first = group
                .entries
                .first()
                .expect("groups are created from an entry");
            let last = group
                .entries
                .last()
                .expect("groups are created from an entry");
            let (error_type, _) = error_type_and_body(first);
            let services = distinct_services(&group.entries);
            let service = (services.len() == 1).then(|| services[0].clone());
            let first_timestamp_entry = timestamp_extreme_entry(&group.entries, true);
            let last_timestamp_entry = timestamp_extreme_entry(&group.entries, false);
            let first_source_entry = first_timestamp_entry.unwrap_or(first);
            let last_source_entry = last_timestamp_entry.unwrap_or(last);
            ErrorGroup {
                level,
                error_type,
                message: first.message.clone(),
                normalized_message: group_signature(&normalized_type, &normalized_body),
                normalized_type,
                normalized_body,
                count: group.entries.len(),
                first_id: first.id,
                last_id: last.id,
                first_timestamp: first_timestamp_entry.and_then(|entry| entry.timestamp.clone()),
                last_timestamp: last_timestamp_entry.and_then(|entry| entry.timestamp.clone()),
                service,
                services,
                first_source: first_source_entry.source.clone(),
                first_line_number: first_source_entry.line_number,
                last_source: last_source_entry.source.clone(),
                last_line_number: last_source_entry.line_number,
                entries: group.entries,
            }
        })
        .collect::<Vec<_>>();
    groups.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.level.cmp(&right.level))
            .then_with(|| left.error_type.cmp(&right.error_type))
            .then_with(|| left.normalized_message.cmp(&right.normalized_message))
    });
    groups
}

fn timestamp_extreme(entries: &[LogEntry], earliest: bool) -> Option<String> {
    timestamp_extreme_entry(entries, earliest).and_then(|entry| entry.timestamp.clone())
}

fn timestamp_extreme_entry(entries: &[LogEntry], earliest: bool) -> Option<&LogEntry> {
    let timestamps = entries.iter().filter_map(|entry| {
        entry
            .timestamp
            .as_deref()
            .and_then(parse_timestamp)
            .map(|instant| (instant, entry))
    });
    let selected = if earliest {
        timestamps.min_by(|(left, _), (right, _)| left.total_cmp(right))
    } else {
        timestamps.max_by(|(left, _), (right, _)| left.total_cmp(right))
    };
    selected.map(|(_, entry)| entry)
}

fn matches_error_filter(entry: &LogEntry, filter: &ErrorGroupFilter) -> bool {
    if !entry.level.as_deref().is_some_and(is_error_level) {
        return false;
    }
    if filter
        .source
        .as_deref()
        .filter(|source| !source.trim().is_empty())
        .is_some_and(|source| entry.source != source)
    {
        return false;
    }
    if filter
        .level
        .as_deref()
        .filter(|level| !level.trim().is_empty())
        .is_some_and(|level| {
            !entry
                .level
                .as_deref()
                .is_some_and(|entry_level| entry_level.trim().eq_ignore_ascii_case(level.trim()))
        })
    {
        return false;
    }
    if filter
        .service
        .as_deref()
        .filter(|service| !service.trim().is_empty())
        .is_some_and(|service| !entry_has_service(entry, service.trim()))
    {
        return false;
    }
    if filter.from.as_deref().is_some_and(|from| {
        entry
            .timestamp
            .as_deref()
            .is_none_or(|timestamp| !at_or_after(timestamp, from))
    }) {
        return false;
    }
    if filter.to.as_deref().is_some_and(|to| {
        entry
            .timestamp
            .as_deref()
            .is_none_or(|timestamp| !at_or_before(timestamp, to))
    }) {
        return false;
    }
    true
}

fn entry_has_service(entry: &LogEntry, service: &str) -> bool {
    entry.fields.iter().any(|(key, value)| {
        is_service_field(key)
            && !value.trim().is_empty()
            && value.trim().eq_ignore_ascii_case(service)
    })
}

fn distinct_services(entries: &[LogEntry]) -> Vec<String> {
    let mut services = Vec::new();
    for entry in entries {
        let Some(service) = service_for_entry(entry) else {
            continue;
        };
        if !services
            .iter()
            .any(|known: &String| known.eq_ignore_ascii_case(service))
        {
            services.push(service.to_string());
        }
    }
    services
}

fn service_for_entry(entry: &LogEntry) -> Option<&str> {
    entry
        .fields
        .iter()
        .filter(|(key, _)| is_service_field(key))
        .map(|(_, value)| value.trim())
        .find(|value| !value.is_empty())
}

fn is_service_field(key: &str) -> bool {
    key.eq_ignore_ascii_case("service") || key.eq_ignore_ascii_case("service.name")
}

pub fn matches_error_group(entry: &LogEntry, level: &str, normalized_message: &str) -> bool {
    entry
        .level
        .as_deref()
        .is_some_and(|entry_level| entry_level.trim().eq_ignore_ascii_case(level))
        && is_error_level(level)
        && error_group_signature(entry) == normalized_message
}

fn error_group_signature(entry: &LogEntry) -> String {
    let (error_type, message_body) = error_type_and_body(entry);
    group_signature(
        &error_type.to_ascii_lowercase(),
        &normalize_message(&message_body),
    )
}

fn group_signature(error_type: &str, normalized_body: &str) -> String {
    if error_type.is_empty() {
        normalized_body.to_string()
    } else {
        format!("{error_type}: {normalized_body}")
    }
}

fn error_type_and_body(entry: &LogEntry) -> (String, String) {
    let error_type = structured_error_type(entry).or_else(|| {
        exception_prefix_regex()
            .captures(&entry.message)
            .and_then(|captures| captures.name("type"))
            .map(|capture| capture.as_str().to_string())
    });
    let Some(error_type) = error_type else {
        return (String::new(), entry.message.clone());
    };
    let body = exception_prefix_regex()
        .captures(&entry.message)
        .filter(|captures| {
            captures
                .name("type")
                .is_some_and(|capture| capture.as_str().eq_ignore_ascii_case(&error_type))
        })
        .and_then(|captures| captures.name("body"))
        .map_or_else(
            || entry.message.clone(),
            |capture| capture.as_str().to_string(),
        );
    (error_type, body)
}

fn structured_error_type(entry: &LogEntry) -> Option<String> {
    [
        "exception.type",
        "exception_type",
        "exception.class",
        "error.type",
        "error_type",
        "error.class",
    ]
    .iter()
    .find_map(|candidate| {
        entry
            .fields
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(candidate))
            .map(|(_, value)| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    })
}

fn normalize_message(message: &str) -> String {
    let mut normalized = timestamp_regex()
        .replace_all(message, "<timestamp>")
        .into_owned();
    normalized = time_regex()
        .replace_all(&normalized, "<timestamp>")
        .into_owned();
    normalized = request_id_regex()
        .replace_all(&normalized, "${prefix}<request_id>")
        .into_owned();
    normalized = request_number_regex()
        .replace_all(&normalized, "$1<request_id>")
        .into_owned();
    normalized
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ")
}

fn timestamp_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r"(?i)\b\d{4}-\d{2}-\d{2}(?:[t ]\d{2}:\d{2}:\d{2}(?:[.,]\d+)?(?:z|[+-]\d{2}:?\d{2})?)?\b",
        )
        .expect("valid timestamp regex")
    })
}

fn time_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX
        .get_or_init(|| Regex::new(r"\b\d{2}:\d{2}:\d{2}(?:[.,]\d+)?\b").expect("valid time regex"))
}

fn request_id_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(?P<prefix>(?:request|req|trace|correlation|span)[ _-]?id\s*[:=]\s*)(?:"[^"]*"|'[^']*'|[a-z0-9][a-z0-9._:-]*)"#,
        )
        .expect("valid request ID regex")
    })
}

fn request_number_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"(?i)\b((?:request|req|trace)\s*(?:#|:|=)?\s+)#?\d+\b")
            .expect("valid request number regex")
    })
}

fn exception_prefix_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r"(?i)^\s*(?P<type>(?:[A-Za-z_$][A-Za-z0-9_$]*\.)*[A-Za-z_$][A-Za-z0-9_$]*(?:Exception|Error|Throwable|Failure|Fault|Problem|Warning|Interrupt|Exit|Signal|Assertion|Timeout|Cancelled|Panic))(?::\s*|\s+|$)(?P<body>.*)$",
        )
        .expect("valid exception prefix regex")
    })
}

fn is_error_level(level: &str) -> bool {
    matches!(
        level.trim().to_ascii_uppercase().as_str(),
        "ERROR" | "FATAL" | "CRITICAL"
    )
}

#[cfg(test)]
mod tests {
    use super::{
        error_groups, error_message_ranking_report, matches_error_group, ErrorGroupFilter,
    };
    use crate::LogStore;

    #[test]
    fn groups_only_error_levels_and_normalizes_identifiable_dynamic_values() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-10T10:00:00Z","level":"error","msg":"ValueError: request_id=req-123 failed on item 41"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-11T11:00:00Z","level":"ERROR","msg":"ValueError: request_id=req-456 failed on item 41"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"level":"ERROR","msg":"ValueError: request_id=req-456 failed on item 42"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"level":"WARN","msg":"request_id=req-789 failed"}"#,
        );
        store.append_line(
            "api.log",
            5,
            r#"{"level":"FATAL","msg":"RuntimeError: request_id=req-456 failed"}"#,
        );

        let groups = error_groups(&store.entries, Some("api.log"));
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].level, "ERROR");
        assert_eq!(groups[0].error_type, "ValueError");
        assert_eq!(
            groups[0].normalized_message,
            "valueerror: request_id=<request_id> failed on item 41"
        );
        assert_eq!(groups[0].count, 2);
        assert_eq!(groups[0].first_id, 0);
        assert_eq!(groups[0].last_id, 1);
        assert_eq!(
            groups[0].first_timestamp.as_deref(),
            Some("2026-12-10T10:00:00Z")
        );
        assert_eq!(
            groups[0].last_timestamp.as_deref(),
            Some("2026-12-11T11:00:00Z")
        );
        assert_eq!(groups[0].entries.len(), 2);
        assert_eq!(
            groups[1].normalized_message,
            "valueerror: request_id=<request_id> failed on item 42"
        );
        assert_eq!(groups[2].level, "FATAL");
        assert_eq!(groups[2].error_type, "RuntimeError");
    }

    #[test]
    fn aggregate_timestamps_follow_chronology_not_input_order() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-14T10:00:05Z","level":"ERROR","msg":"connection failed request_id=one"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","msg":"connection failed request_id=two"}"#,
        );

        let groups = error_groups(&store.entries, None);

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].first_id, 0);
        assert_eq!(groups[0].last_id, 1);
        assert_eq!(
            groups[0].first_timestamp.as_deref(),
            Some("2026-12-14T10:00:00Z")
        );
        assert_eq!(
            groups[0].last_timestamp.as_deref(),
            Some("2026-12-14T10:00:05Z")
        );
    }

    #[test]
    fn group_locations_follow_timestamp_extrema_across_sources() {
        let mut store = LogStore::new();
        store.append_line(
            "invalid.log",
            11,
            r#"{"timestamp":"invalid","level":"ERROR","msg":"connection failed request_id=one"}"#,
        );
        store.append_line(
            "latest.log",
            23,
            r#"{"timestamp":"2026-12-14T10:00:05Z","level":"ERROR","msg":"connection failed request_id=two"}"#,
        );
        store.append_line(
            "earliest.log",
            37,
            r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","msg":"connection failed request_id=three"}"#,
        );
        store.append_line(
            "missing.log",
            49,
            r#"{"level":"ERROR","msg":"connection failed request_id=four"}"#,
        );
        let entries = store.entries.iter().rev().cloned().collect::<Vec<_>>();

        let groups = error_groups(&entries, None);

        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(group.first_id, 0);
        assert_eq!(group.last_id, 3);
        assert_eq!(
            group.first_timestamp.as_deref(),
            Some("2026-12-14T10:00:00Z")
        );
        assert_eq!(group.first_source, "earliest.log");
        assert_eq!(group.first_line_number, 37);
        assert_eq!(
            group.last_timestamp.as_deref(),
            Some("2026-12-14T10:00:05Z")
        );
        assert_eq!(group.last_source, "latest.log");
        assert_eq!(group.last_line_number, 23);
        assert_eq!(
            group
                .entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
    }

    #[test]
    fn group_locations_fall_back_to_id_extrema_without_valid_timestamps() {
        let mut store = LogStore::new();
        store.append_line(
            "first.log",
            11,
            r#"{"level":"ERROR","msg":"connection failed request_id=one"}"#,
        );
        store.append_line(
            "last.log",
            23,
            r#"{"timestamp":"invalid","level":"ERROR","msg":"connection failed request_id=two"}"#,
        );
        let entries = store.entries.iter().rev().cloned().collect::<Vec<_>>();

        let groups = error_groups(&entries, None);

        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(group.first_id, 0);
        assert_eq!(group.last_id, 1);
        assert_eq!(group.first_timestamp, None);
        assert_eq!(group.last_timestamp, None);
        assert_eq!(group.first_source, "first.log");
        assert_eq!(group.first_line_number, 11);
        assert_eq!(group.last_source, "last.log");
        assert_eq!(group.last_line_number, 23);
    }

    #[test]
    fn equal_timestamp_locations_use_first_and_last_ids() {
        let mut store = LogStore::new();
        store.append_line(
            "first.log",
            11,
            r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","msg":"connection failed request_id=one"}"#,
        );
        store.append_line(
            "last.log",
            23,
            r#"{"timestamp":"2026-12-14T11:00:00+01:00","level":"ERROR","msg":"connection failed request_id=two"}"#,
        );
        let entries = store.entries.iter().rev().cloned().collect::<Vec<_>>();

        let groups = error_groups(&entries, None);

        assert_eq!(groups.len(), 1);
        let group = &groups[0];
        assert_eq!(
            group.first_timestamp.as_deref(),
            Some("2026-12-14T10:00:00Z")
        );
        assert_eq!(group.first_source, "first.log");
        assert_eq!(group.first_line_number, 11);
        assert_eq!(
            group.last_timestamp.as_deref(),
            Some("2026-12-14T11:00:00+01:00")
        );
        assert_eq!(group.last_source, "last.log");
        assert_eq!(group.last_line_number, 23);
    }

    #[test]
    fn structured_exception_type_is_part_of_the_group_signature() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"ERROR","error_type":"ValueError","msg":"invalid item 27"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"ERROR","error_type":"TypeError","msg":"invalid item 27"}"#,
        );
        let groups = error_groups(&store.entries, None);

        assert_eq!(groups.len(), 2);
        assert_ne!(groups[0].normalized_message, groups[1].normalized_message);
        assert!(groups.iter().all(|group| group.count == 1));
    }

    #[test]
    fn normalizes_explicit_request_numbers_but_preserves_business_numbers() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"ERROR","msg":"ValueError: request 41 failed for order 10"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"ERROR","msg":"ValueError: request 42 failed for order 10"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"level":"ERROR","msg":"ValueError: order 41 failed"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"level":"ERROR","msg":"ValueError: order 42 failed"}"#,
        );
        store.append_line(
            "api.log",
            5,
            r#"{"level":"ERROR","msg":"ValueError: request failed for order 41"}"#,
        );

        let groups = error_groups(&store.entries, None);

        assert_eq!(groups.len(), 4);
        let request_group = groups
            .iter()
            .find(|group| group.normalized_message.contains("request <request_id>"))
            .expect("request numbers form a group");
        assert_eq!(request_group.count, 2);
        assert!(groups
            .iter()
            .any(|group| { group.normalized_message == "valueerror: order 41 failed" }));
        assert!(groups
            .iter()
            .any(|group| { group.normalized_message == "valueerror: order 42 failed" }));
        assert!(groups.iter().any(|group| {
            group.normalized_message == "valueerror: request failed for order 41"
        }));
    }

    #[test]
    fn representative_exception_type_uses_the_lowest_entry_id() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"ERROR","msg":"valueerror: request_id=first failed"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"level":"ERROR","msg":"ValueError: request_id=second failed"}"#,
        );
        let entries = store.entries.iter().rev().cloned().collect::<Vec<_>>();

        let groups = error_groups(&entries, None);

        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].error_type, "valueerror");
        assert_eq!(groups[0].message, store.entries[0].message);
        assert_eq!(groups[0].first_id, 0);
    }

    #[test]
    fn group_match_is_exact_on_level_type_and_normalized_message() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"level":"error","msg":"ValueError: request 456 failed for item 41"}"#,
        );
        let entry = &store.entries[0];

        assert!(matches_error_group(
            entry,
            "ERROR",
            "valueerror: request <request_id> failed for item 41"
        ));
        assert!(!matches_error_group(
            entry,
            "ERROR",
            "typeerror: request <request_id> failed for item 41"
        ));
        assert!(!matches_error_group(
            entry,
            "FATAL",
            "valueerror: request <request_id> failed for item 41"
        ));
        assert!(!matches_error_group(
            entry,
            "ERROR",
            "valueerror: request <request_id> failed for item 42"
        ));
    }

    #[test]
    fn error_message_rankings_keep_exact_messages_and_sort_ties_by_message() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-14T10:00:02Z","level":"ERROR","service":"checkout","msg":"Order 41 failed"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-14T10:00:01Z","level":"ERROR","service":"checkout","msg":"Order 42 failed"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","service":"checkout","msg":"Order 41 failed"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"timestamp":"not-a-timestamp","level":"ERROR","service":"checkout","msg":"Order 41 failed"}"#,
        );
        store.append_line(
            "api.log",
            5,
            r#"{"timestamp":"2026-12-14T10:00:02Z","level":"ERROR","service":"checkout","msg":"Order 43 failed"}"#,
        );
        store.append_line(
            "api.log",
            6,
            r#"{"timestamp":"2026-12-14T10:00:01Z","level":"ERROR","service":"checkout","msg":"Order 43 failed"}"#,
        );
        store.append_line(
            "api.log",
            7,
            r#"{"level":"ERROR","service":"checkout","msg":"Order 42 failed"}"#,
        );
        store.append_line(
            "api.log",
            8,
            r#"{"timestamp":"unparseable","level":"ERROR","service":"checkout","msg":"Order 44 failed"}"#,
        );
        store.append_line(
            "api.log",
            9,
            r#"{"level":"WARN","service":"checkout","msg":"Order 41 failed"}"#,
        );
        let entries = [2, 1, 0, 3, 5, 4, 6, 7, 8]
            .into_iter()
            .map(|index| store.entries[index].clone())
            .collect::<Vec<_>>();

        let report = error_message_ranking_report(&entries, &ErrorGroupFilter::default());

        assert_eq!(report.total, 4);
        assert_eq!(report.total_entries, 8);
        assert_eq!(report.rankings[0].message, "Order 41 failed");
        assert_eq!(report.rankings[0].count, 3);
        assert_eq!(
            report.rankings[0]
                .entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            vec![2, 0, 3]
        );
        assert_eq!(
            report.rankings[0].first_timestamp.as_deref(),
            Some("2026-12-14T10:00:00Z")
        );
        assert_eq!(
            report.rankings[0].last_timestamp.as_deref(),
            Some("2026-12-14T10:00:02Z")
        );
        assert_eq!(report.rankings[1].message, "Order 42 failed");
        assert_eq!(report.rankings[1].count, 2);
        assert_eq!(report.rankings[2].message, "Order 43 failed");
        assert_eq!(report.rankings[2].count, 2);
        assert_eq!(report.rankings[3].message, "Order 44 failed");
        assert_eq!(report.rankings[3].count, 1);
        assert_eq!(report.rankings[3].first_timestamp, None);
        assert_eq!(report.rankings[3].last_timestamp, None);
    }

    #[test]
    fn error_message_rankings_apply_filters_and_exclude_unparseable_times_from_bounds() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-14T10:00:00Z","level":"ERROR","service":"Payments","msg":"Charge failed"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-14T10:00:02Z","level":"ERROR","service":"payments","msg":"Charge failed"}"#,
        );
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2026-12-14T10:00:01Z","level":"ERROR","service":"checkout","msg":"Charge failed"}"#,
        );
        store.append_line(
            "api.log",
            4,
            r#"{"timestamp":"2026-12-14T10:00:01Z","level":"WARN","service":"payments","msg":"Charge failed"}"#,
        );
        store.append_line(
            "worker.log",
            1,
            r#"{"timestamp":"2026-12-14T10:00:01Z","level":"ERROR","service":"payments","msg":"Charge failed"}"#,
        );
        store.append_line(
            "api.log",
            5,
            r#"{"timestamp":"not-a-timestamp","level":"ERROR","service":"payments","msg":"Charge failed"}"#,
        );
        store.append_line(
            "api.log",
            6,
            r#"{"level":"ERROR","service":"payments","msg":"Charge failed"}"#,
        );

        let filter = ErrorGroupFilter {
            source: Some("api.log".to_string()),
            service: Some("payments".to_string()),
            level: Some("error".to_string()),
            from: Some("2026-12-14T10:00:00Z".to_string()),
            to: Some("2026-12-14T10:00:02Z".to_string()),
        };
        let report = error_message_ranking_report(&store.entries, &filter);

        assert_eq!(report.total, 1);
        assert_eq!(report.total_entries, 2);
        assert_eq!(report.rankings[0].count, 2);
        assert_eq!(
            report.rankings[0]
                .entries
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert_eq!(
            report.rankings[0].first_timestamp.as_deref(),
            Some("2026-12-14T10:00:00Z")
        );
        assert_eq!(
            report.rankings[0].last_timestamp.as_deref(),
            Some("2026-12-14T10:00:02Z")
        );
    }
}
