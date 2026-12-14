//! 按请求标识汇总多个日志来源中的事件。

use crate::{request_trail::build_request_trail_from_entries, LogEntry, LogStore};
use regex::Regex;
use serde::Serialize;
use std::str::FromStr;
use std::sync::OnceLock;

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

#[derive(Clone, Debug, Serialize)]
pub struct RequestContext {
    pub identifier: RequestIdentifier,
    pub entries: Vec<RequestContextEntry>,
}

/// 从一条日志记录中提取 JSON 字段或常见键值文本中的请求标识。
///
/// 文本格式支持 `request_id=value`、`request=value`、`req_id: value`、`trace=value`、`traceId=value` 等
/// 常见写法。只提取明确标注的标识，不对任意文本猜测请求编号。
pub fn extract_request_identifiers(entry: &LogEntry) -> Vec<RequestIdentifier> {
    let mut identifiers = Vec::new();

    for (key, value) in &entry.fields {
        let field_name = key.rsplit('.').next().unwrap_or(key);
        if let Some(kind) = identifier_kind(field_name) {
            push_identifier(&mut identifiers, kind, value);
        }
    }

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

pub fn build_request_context(store: &LogStore, identifier: &RequestIdentifier) -> RequestContext {
    let entries = store
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| {
            extract_request_identifiers(entry)
                .iter()
                .any(|candidate| candidate == identifier)
        })
        .map(|(position, entry)| RequestContextEntry {
            position,
            entry_id: entry.id,
            entry: entry.clone(),
        })
        .collect();

    RequestContext {
        identifier: identifier.clone(),
        entries,
    }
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
        extract_request_identifiers, RequestIdentifier, RequestIdentifierKind,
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
    fn request_context_matches_exact_identifiers_and_preserves_store_order() {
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
        store.append_line("other-request.log", 2, "ERROR request_id=r-70 failed");
        store.append_line("other-kind.log", 1, "ERROR trace_id=r-7 failed");
        store.append_line("exception.log", 5, "ERROR request_id=r-7 exception raised");

        let context = build_request_context(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::RequestId,
                value: "r-7".to_string(),
            },
        );

        assert_eq!(context.identifier.value, "r-7");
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
                (0, 0, "late.log"),
                (1, 1, "early.log"),
                (4, 4, "exception.log")
            ]
        );
        assert_eq!(context.entries[0].entry.raw, store.entries[0].raw);
        assert_eq!(context.entries[1].entry.line_number, 9);
    }

    #[test]
    fn request_context_ignores_json_message_mentions_and_unlabelled_exceptions() {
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

        let context = build_request_context(
            &store,
            &RequestIdentifier {
                kind: RequestIdentifierKind::RequestId,
                value: "r-7".to_string(),
            },
        );

        assert!(context.entries.is_empty());
    }
}
