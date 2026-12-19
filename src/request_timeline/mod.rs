//! 按请求标识汇总多个日志来源中的事件。

use crate::time_navigation::parse_timestamp;
use crate::{request_trail::build_request_trail_from_entries, LogEntry, LogStore};
use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;
use std::{collections::BTreeMap, str::FromStr};

pub use crate::request_trail::{RequestEvent, RequestTrail as RequestTimeline};

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RequestIdentifierKind {
    RequestId,
    TraceId,
}

impl FromStr for RequestIdentifierKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_ascii_lowercase().as_str() {
            "request_id" | "request-id" | "requestid" | "req_id" | "req-id" | "reqid" => {
                Ok(Self::RequestId)
            }
            "trace_id" | "trace-id" | "traceid" => Ok(Self::TraceId),
            _ => Err(format!("不支持的请求标识类型：{value}")),
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct RequestIdentifier {
    pub kind: RequestIdentifierKind,
    pub value: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct RequestContextEntry {
    pub position: usize,
    pub entry_id: usize,
    pub entry: LogEntry,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RequestContextSortOrder {
    TimestampThenSourceLine,
    SourceLine,
}

#[derive(Clone, Debug, Serialize)]
pub struct RequestContext {
    pub identifier: RequestIdentifier,
    pub sort_order: RequestContextSortOrder,
    pub entries: Vec<RequestContextEntry>,
}

/// 从一条日志记录中提取 JSON 字段或常见键值文本中的请求标识。
///
/// 文本格式支持 `request_id=value`、`request=value`、`req_id: value`、`trace=value`、`traceId=value` 等
/// 常见写法。只提取明确标注的标识，不对任意文本猜测请求编号。
pub fn extract_request_identifiers(entry: &LogEntry) -> Vec<RequestIdentifier> {
    let mut identifiers = extract_field_identifiers(&entry.fields);

    // JSON 字段已从 fields 提取；扫描原始内容仅用于非 JSON 键值日志，
    // 避免把 JSON message 字符串中偶然出现的示例文本当成真实标识。
    if serde_json::from_str::<serde_json::Value>(&entry.raw).is_err() {
        for captures in text_identifier_regex().captures_iter(&entry.raw) {
            let Some(kind) = captures
                .name("key")
                .and_then(|value| identifier_kind(value.as_str()))
            else {
                continue;
            };
            let value = captures
                .name("double")
                .or_else(|| captures.name("single"))
                .or_else(|| captures.name("bare"))
                .map(|value| value.as_str())
                .unwrap_or_default();
            push_identifier(&mut identifiers, kind, value);
        }
    }

    identifiers
}

/// 从所有已加载日志中汇总具有相同标识值的记录。
///
/// 如果 request_id 与 trace_id 使用同一个值，两类记录都会纳入时间线。
pub fn build_request_timeline(store: &LogStore, request_id: &str) -> RequestTimeline {
    build_timeline(store, request_id, None)
}

/// 按标识类型和值精确汇总记录，适用于界面已知用户点击的是哪类标识的场景。
pub fn build_request_timeline_for(
    store: &LogStore,
    identifier: &RequestIdentifier,
) -> RequestTimeline {
    build_timeline(store, &identifier.value, Some(&identifier.kind))
}

pub fn render_request_timeline_markdown(timeline: &RequestTimeline) -> String {
    let mut markdown = format!(
        "# Request timeline\n\nRequest ID: {}\n\n## Events\n\n",
        timeline.request_id
    );

    for (index, event) in timeline
        .events
        .iter()
        .chain(&timeline.undated_events)
        .enumerate()
    {
        let timestamp = event.timestamp.as_deref().unwrap_or("[no timestamp]");
        markdown.push_str(&format!(
            "### Event {}\n\n- Timestamp: {}\n- Source path: {}\n- Line number: {}\n- Raw log line:\n\n",
            index + 1,
            timestamp,
            event.source,
            event.line_number
        ));

        let longest_backtick_run = event
            .raw
            .chars()
            .fold((0, 0), |(longest, current), character| {
                if character == '`' {
                    let current = current + 1;
                    (longest.max(current), current)
                } else {
                    (longest, 0)
                }
            })
            .0;
        let fence = "`".repeat(longest_backtick_run.max(2) + 1);
        markdown.push_str(&format!("{fence}text\n"));
        markdown.push_str(&event.raw);
        if !event.raw.ends_with('\n') {
            markdown.push('\n');
        }
        markdown.push_str(&format!("{fence}\n\n"));
    }

    markdown
}

pub fn build_request_context(store: &LogStore, identifier: &RequestIdentifier) -> RequestContext {
    let mut entries: Vec<RequestContextEntry> = store
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| json_has_request_identifier(&entry.raw, identifier))
        .map(|(position, entry)| RequestContextEntry {
            position,
            entry_id: entry.id,
            entry: entry.clone(),
        })
        .collect();

    let has_timestamp = entries.iter().any(|record| {
        record
            .entry
            .timestamp
            .as_deref()
            .and_then(parse_timestamp)
            .is_some()
    });
    entries.sort_by(|left, right| {
        let left_time = left.entry.timestamp.as_deref().and_then(parse_timestamp);
        let right_time = right.entry.timestamp.as_deref().and_then(parse_timestamp);
        match (left_time, right_time) {
            (Some(left_time), Some(right_time)) => left_time
                .total_cmp(&right_time)
                .then_with(|| compare_source_line(left, right)),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => compare_source_line(left, right),
        }
    });

    RequestContext {
        identifier: identifier.clone(),
        sort_order: if has_timestamp {
            RequestContextSortOrder::TimestampThenSourceLine
        } else {
            RequestContextSortOrder::SourceLine
        },
        entries,
    }
}

fn json_has_request_identifier(raw: &str, identifier: &RequestIdentifier) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    json_value_has_request_identifier(&value, identifier)
}

fn json_value_has_request_identifier(
    value: &serde_json::Value,
    identifier: &RequestIdentifier,
) -> bool {
    match value {
        serde_json::Value::Object(object) => object.iter().any(|(key, value)| {
            let matching_key = match identifier.kind {
                RequestIdentifierKind::RequestId => key == "request_id",
                RequestIdentifierKind::TraceId => key == "trace_id",
            };
            let matching_value = match value {
                serde_json::Value::String(value) => value == &identifier.value,
                serde_json::Value::Number(value) => value.to_string() == identifier.value,
                _ => false,
            };
            (matching_key && matching_value) || json_value_has_request_identifier(value, identifier)
        }),
        serde_json::Value::Array(values) => values
            .iter()
            .any(|value| json_value_has_request_identifier(value, identifier)),
        _ => false,
    }
}

fn extract_field_identifiers(fields: &BTreeMap<String, String>) -> Vec<RequestIdentifier> {
    let mut identifiers = Vec::new();
    for (key, value) in fields {
        let field_name = key.rsplit('.').next().unwrap_or(key);
        if let Some(kind) = identifier_kind(field_name) {
            push_identifier(&mut identifiers, kind, value);
        }
    }
    identifiers
}

fn compare_source_line(
    left: &RequestContextEntry,
    right: &RequestContextEntry,
) -> std::cmp::Ordering {
    left.entry
        .source
        .cmp(&right.entry.source)
        .then_with(|| left.entry.line_number.cmp(&right.entry.line_number))
        .then_with(|| left.position.cmp(&right.position))
}

fn build_timeline(
    store: &LogStore,
    request_id: &str,
    kind: Option<&RequestIdentifierKind>,
) -> RequestTimeline {
    let entries = store.entries.iter().filter(|entry| {
        extract_request_identifiers(entry).iter().any(|identifier| {
            identifier.value == request_id && kind.is_none_or(|kind| &identifier.kind == kind)
        })
    });
    build_request_trail_from_entries(request_id, entries)
}

fn identifier_kind(name: &str) -> Option<RequestIdentifierKind> {
    let normalized = name
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect::<String>();
    match normalized.as_str() {
        "requestid" | "request" | "reqid" => Some(RequestIdentifierKind::RequestId),
        "traceid" | "trace" => Some(RequestIdentifierKind::TraceId),
        _ => None,
    }
}

fn push_identifier(
    identifiers: &mut Vec<RequestIdentifier>,
    kind: RequestIdentifierKind,
    value: &str,
) {
    if value.is_empty() {
        return;
    }
    let identifier = RequestIdentifier {
        kind,
        value: value.to_string(),
    };
    if !identifiers.contains(&identifier) {
        identifiers.push(identifier);
    }
}

fn text_identifier_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r#"(?i)(?:^|[^A-Za-z0-9_-])(?P<key>request[_-]?id|requestid|request|req[_-]?id|reqid|trace[_-]?id|traceid|trace)\s*[:=]\s*(?:"(?P<double>[^"]*)"|'(?P<single>[^']*)'|(?P<bare>[^\s,;\)\}\]]+))"#,
        )
        .expect("请求标识匹配规则是固定有效的正则表达式")
    })
}

#[cfg(test)]
mod tests {
    use super::{
        build_request_context, build_request_timeline, build_request_timeline_for,
        extract_request_identifiers, render_request_timeline_markdown, RequestContextSortOrder,
        RequestIdentifier, RequestIdentifierKind,
    };
    use crate::LogStore;

    #[test]
    fn extracts_nested_json_aliases_and_common_text_key_values() {
        let mut store = LogStore::new();
        store.append_line(
            "api.jsonl",
            1,
            r#"{"context":{"requestId":"r-7"},"trace_id":"t-2"}"#,
        );
        store.append_line(
            "worker.log",
            1,
            "INFO request-id='r-7' traceId=t-2 accepted",
        );
        store.append_line("gateway.log", 1, "INFO request=r-7 trace=t-2 accepted");
        store.append_line(
            "legacy.log",
            1,
            "INFO request=legacy-req trace=legacy-trace accepted",
        );

        let identifiers = store
            .entries
            .iter()
            .flat_map(extract_request_identifiers)
            .collect::<Vec<_>>();

        assert!(identifiers.contains(&RequestIdentifier {
            kind: RequestIdentifierKind::RequestId,
            value: "r-7".to_string(),
        }));
        assert!(identifiers.contains(&RequestIdentifier {
            kind: RequestIdentifierKind::TraceId,
            value: "t-2".to_string(),
        }));
        assert!(identifiers.contains(&RequestIdentifier {
            kind: RequestIdentifierKind::RequestId,
            value: "legacy-req".to_string(),
        }));
        assert!(identifiers.contains(&RequestIdentifier {
            kind: RequestIdentifierKind::TraceId,
            value: "legacy-trace".to_string(),
        }));
    }

    #[test]
    fn matches_exact_values_by_identifier_kind_without_scanning_json_messages() {
        let mut store = LogStore::new();
        store.append_line(
            "api.jsonl",
            1,
            r#"{"request_id":"r-7","message":"request_id=r-70"}"#,
        );
        store.append_line("api.jsonl", 2, r#"{"request_id":"r-70"}"#);
        store.append_line("worker.log", 1, "INFO request_id=r-70");
        store.append_line("trace.log", 1, "INFO trace_id=r-7");
        store.append_line("notes.jsonl", 1, r#"{"message":"request_id=r-7"}"#);

        let request_timeline = build_request_timeline_for(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::RequestId,
                value: "r-7".to_string(),
            },
        );
        let trace_timeline = build_request_timeline_for(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::TraceId,
                value: "r-7".to_string(),
            },
        );
        let untyped_timeline = build_request_timeline(&store, "r-7");

        assert_eq!(request_timeline.undated_events.len(), 1);
        assert_eq!(request_timeline.undated_events[0].source, "api.jsonl");
        assert!(trace_timeline.events.is_empty());
        assert_eq!(trace_timeline.undated_events.len(), 1);
        assert_eq!(trace_timeline.undated_events[0].source, "trace.log");
        assert_eq!(untyped_timeline.undated_events.len(), 2);
    }

    #[test]
    fn sorts_events_calculates_known_intervals_and_separates_undated_records() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            3,
            r#"{"timestamp":"2026-12-10T10:00:05Z","request_id":"r-7","message":"done"}"#,
        );
        store.append_line(
            "worker.log",
            4,
            "2026-12-10T10:00:01Z INFO request_id=r-7 started",
        );
        store.append_line("queue.log", 8, "request_id=r-7 queued");
        store.append_line("other.log", 1, "2026-12-10T10:00:02Z INFO request_id=x");
        store.append_line(
            "db.log",
            11,
            r#"{"timestamp":"2026-12-10T10:00:03Z","request_id":"r-7","message":"stored"}"#,
        );

        let timeline = build_request_timeline(&store, "r-7");

        assert_eq!(
            timeline
                .events
                .iter()
                .map(|event| (event.source.as_str(), event.line_number))
                .collect::<Vec<_>>(),
            vec![("worker.log", 4), ("db.log", 11), ("api.log", 3)]
        );
        assert_eq!(timeline.events[0].interval_seconds, None);
        assert_eq!(timeline.events[1].interval_seconds, Some(2.0));
        assert_eq!(timeline.events[2].interval_seconds, Some(2.0));
        assert_eq!(
            timeline.observed_time_span,
            Some(crate::request_trail::ObservedTimeSpan {
                start: "2026-12-10T10:00:01Z".to_string(),
                end: "2026-12-10T10:00:05Z".to_string(),
                duration_seconds: 4.0,
            })
        );
        assert_eq!(timeline.undated_events.len(), 1);
        assert_eq!(timeline.undated_events[0].source, "queue.log");
        assert_eq!(timeline.undated_events[0].interval_seconds, None);
    }

    #[test]
    fn explicit_identifier_kind_avoids_cross_kind_value_collisions() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "request_id=same");
        store.append_line("worker.log", 1, "trace_id=same");
        store.append_line("jobs.log", 2, "INFO trace_id=same processed");

        let timeline = build_request_timeline_for(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::TraceId,
                value: "same".to_string(),
            },
        );

        assert_eq!(timeline.events.len(), 0);
        assert_eq!(timeline.undated_events.len(), 2);
        assert_eq!(timeline.undated_events[0].source, "worker.log");
        assert_eq!(timeline.undated_events[1].source, "jobs.log");
    }

    #[test]
    fn request_context_matches_exact_json_identifiers_and_sorts_by_time_then_source_line() {
        let mut store = LogStore::new();
        store.append_line(
            "late.log",
            4,
            r#"{"timestamp":"2026-12-10T10:00:05Z","request_id":"r-7"}"#,
        );
        store.append_line(
            "early.log",
            9,
            r#"{"timestamp":"2026-12-10T10:00:01Z","request_id":"r-7"}"#,
        );
        store.append_line(
            "zeta.log",
            2,
            r#"{"request_id":"r-7","message":"undated later source"}"#,
        );
        store.append_line(
            "middle.log",
            4,
            r#"{"timestamp":"2026-12-10T10:00:01Z","request_id":"r-7"}"#,
        );
        store.append_line(
            "alpha.log",
            1,
            r#"{"request_id":"r-7","message":"undated earlier source"}"#,
        );
        store.append_line("other-request.log", 2, r#"{"request_id":"r-70"}"#);
        store.append_line("plain.log", 1, "ERROR request_id=r-7 exception raised");
        store.append_line("other-kind.log", 1, r#"{"trace_id":"r-7"}"#);

        let context = build_request_context(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::RequestId,
                value: "r-7".to_string(),
            },
        );

        assert_eq!(context.identifier.value, "r-7");
        assert_eq!(
            context.sort_order,
            RequestContextSortOrder::TimestampThenSourceLine
        );
        assert_eq!(
            context
                .entries
                .iter()
                .map(|record| (
                    record.position,
                    record.entry_id,
                    record.entry.source.as_str()
                ))
                .collect::<Vec<_>>(),
            vec![
                (1, 1, "early.log"),
                (3, 3, "middle.log"),
                (0, 0, "late.log"),
                (4, 4, "alpha.log"),
                (2, 2, "zeta.log")
            ]
        );
        assert_eq!(context.entries[0].entry.raw, store.entries[1].raw);
        assert_eq!(context.entries[1].entry.line_number, 4);
        assert_eq!(context.entries[3].entry.raw, store.entries[4].raw);
    }

    #[test]
    fn request_context_only_matches_exact_json_fields_not_aliases_or_text() {
        let mut store = LogStore::new();
        store.append_line(
            "message.jsonl",
            1,
            r#"{"message":"request_id=r-7 was mentioned in an example"}"#,
        );
        store.append_line(
            "exception.jsonl",
            2,
            r#"{"level":"ERROR","message":"exception while processing request r-7"}"#,
        );
        store.append_line("alias.jsonl", 3, r#"{"request":"r-7"}"#);
        store.append_line("short-alias.jsonl", 4, r#"{"req_id":"r-7"}"#);
        store.append_line("camel-case.jsonl", 5, r#"{"requestId":"r-7"}"#);
        store.append_line("case-variant.jsonl", 6, r#"{"Request_id":"r-7"}"#);
        store.append_line("nested.jsonl", 7, r#"{"context":{"request_id":"r-7"}}"#);

        let context = build_request_context(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::RequestId,
                value: "r-7".to_string(),
            },
        );

        assert_eq!(context.entries.len(), 1);
        assert_eq!(
            context
                .entries
                .iter()
                .map(|record| record.entry.source.as_str())
                .collect::<Vec<_>>(),
            vec!["nested.jsonl"]
        );
    }

    #[test]
    fn request_context_matches_numeric_json_values_without_trimming_strings() {
        let mut store = LogStore::new();
        store.append_line("numeric.jsonl", 1, r#"{"request_id":42}"#);
        store.append_line("spaced.jsonl", 2, r#"{"request_id":" r-7 "}"#);
        store.append_line("trimmed.jsonl", 3, r#"{"request_id":"r-7"}"#);

        let numeric = build_request_context(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::RequestId,
                value: "42".to_string(),
            },
        );
        let spaced = build_request_context(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::RequestId,
                value: " r-7 ".to_string(),
            },
        );

        assert_eq!(numeric.entries.len(), 1);
        assert_eq!(numeric.entries[0].entry.source, "numeric.jsonl");
        assert_eq!(spaced.entries.len(), 1);
        assert_eq!(spaced.entries[0].entry.source, "spaced.jsonl");
    }

    #[test]
    fn request_context_sorts_undated_entries_by_source_and_line() {
        let mut store = LogStore::new();
        store.append_line("worker.log", 9, r#"{"request_id":"r-7"}"#);
        store.append_line("api.log", 8, r#"{"request_id":"r-7"}"#);
        store.append_line("worker.log", 2, r#"{"request_id":"r-7"}"#);

        let context = build_request_context(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::RequestId,
                value: "r-7".to_string(),
            },
        );

        assert_eq!(context.sort_order, RequestContextSortOrder::SourceLine);
        assert_eq!(
            context
                .entries
                .iter()
                .map(|record| (
                    record.position,
                    record.entry.source.as_str(),
                    record.entry.line_number
                ))
                .collect::<Vec<_>>(),
            vec![
                (1, "api.log", 8),
                (2, "worker.log", 2),
                (0, "worker.log", 9)
            ]
        );
    }

    #[test]
    fn renders_request_timeline_markdown_with_duplicates_and_exact_raw_lines() {
        let mut store = LogStore::new();
        let raw = "2026-12-10T10:00:00Z INFO request_id=r-7 payload=```";
        store.append_line("/var/log/api.log", 42, raw);
        store.append_line("/var/log/api.log", 42, raw);
        store.append_line("/var/log/worker.log", 8, "INFO request_id=r-7 queued");

        let timeline = build_request_timeline(&store, "r-7");
        let original_timeline = timeline.clone();
        let markdown = render_request_timeline_markdown(&timeline);

        assert!(markdown.contains("Request ID: r-7"));
        assert_eq!(markdown.matches("### Event ").count(), 3);
        assert_eq!(markdown.matches(raw).count(), 2);
        assert!(markdown.contains(&format!("````text\n{raw}\n````")));
        assert!(markdown.contains("Timestamp: 2026-12-10T10:00:00Z"));
        assert!(markdown.contains("Timestamp: [no timestamp]"));
        assert!(markdown.contains("Source path: /var/log/api.log"));
        assert!(markdown.contains("Line number: 42"));
        assert!(markdown.contains("Source path: /var/log/worker.log"));
        assert!(markdown.contains("Line number: 8"));
        assert_eq!(timeline, original_timeline);
    }
}
