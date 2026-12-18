//! 按请求编号汇总多个日志来源中的事件。

use crate::{
    request_timeline::extract_request_identifiers, time_navigation::parse_timestamp, LogEntry,
    LogStore,
};
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RequestEvent {
    /// 用于跳回现有日志上下文视图的条目编号。
    pub id: usize,
    pub source: String,
    pub line_number: usize,
    pub timestamp: Option<String>,
    pub level: Option<String>,
    pub message: String,
    pub raw: String,
    pub fields: BTreeMap<String, String>,
    /// 与上一条有时间事件的间隔秒数。
    pub interval_seconds: Option<f64>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct RequestTrail {
    pub request_id: String,
    /// 可识别时间的事件按时间升序排列。
    pub events: Vec<RequestEvent>,
    /// 缺少可识别时间的事件单独列出，不参与时间排序。
    pub undated_events: Vec<RequestEvent>,
    pub observed_time_span: Option<ObservedTimeSpan>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct ObservedTimeSpan {
    pub start: String,
    pub end: String,
    pub duration_seconds: f64,
}

/// 从已加载的日志中提取指定编号的请求轨迹。
///
/// 自定义规则使用正则表达式。存在捕获组时取第一个捕获组，否则取完整匹配。
/// 自定义规则与 JSON 的 `request_id`、`trace_id` 字段同时生效。
pub fn build_request_trail(
    store: &LogStore,
    request_id: &str,
    text_pattern: Option<&str>,
) -> Result<RequestTrail, regex::Error> {
    let pattern = text_pattern.map(Regex::new).transpose()?;
    let entries = store
        .entries
        .iter()
        .filter(|entry| matches_request_id(entry, request_id, pattern.as_ref()));
    Ok(build_request_trail_from_entries(request_id, entries))
}

pub(crate) fn build_request_trail_from_entries<'a>(
    request_id: &str,
    entries: impl IntoIterator<Item = &'a LogEntry>,
) -> RequestTrail {
    let mut dated_events = Vec::new();
    let mut undated_events = Vec::new();

    for entry in entries {
        let parsed_time = entry.timestamp.as_deref().and_then(parse_timestamp);
        let event = RequestEvent {
            id: entry.id,
            source: entry.source.clone(),
            line_number: entry.line_number,
            timestamp: entry.timestamp.clone(),
            level: entry.level.clone(),
            message: entry.message.clone(),
            raw: entry.raw.clone(),
            fields: entry.fields.clone(),
            interval_seconds: None,
        };

        if let Some(parsed_time) = parsed_time {
            dated_events.push((parsed_time, event));
        } else {
            undated_events.push(event);
        }
    }

    dated_events.sort_by(|left, right| left.0.total_cmp(&right.0));
    let observed_time_span = dated_events.first().zip(dated_events.last()).map(
        |((start_time, start_event), (end_time, end_event))| ObservedTimeSpan {
            start: start_event.timestamp.clone().unwrap_or_default(),
            end: end_event.timestamp.clone().unwrap_or_default(),
            duration_seconds: round_seconds(end_time - start_time),
        },
    );

    let mut previous_time: Option<f64> = None;
    let events = dated_events
        .into_iter()
        .map(|(timestamp, mut event)| {
            event.interval_seconds =
                previous_time.map(|previous| round_seconds(timestamp - previous));
            previous_time = Some(timestamp);
            event
        })
        .collect();

    RequestTrail {
        request_id: request_id.to_string(),
        events,
        undated_events,
        observed_time_span,
    }
}

fn round_seconds(seconds: f64) -> f64 {
    (seconds * 1_000_000.0).round() / 1_000_000.0
}

fn matches_request_id(entry: &LogEntry, request_id: &str, pattern: Option<&Regex>) -> bool {
    if let Some(pattern) = pattern {
        let has_json_identifier = entry.fields.iter().any(|(key, value)| {
            let field_name = key.rsplit('.').next().unwrap_or(key);
            matches!(
                field_name.to_ascii_lowercase().as_str(),
                "request_id" | "trace_id"
            ) && value == request_id
        });
        if has_json_identifier {
            return true;
        }

        return pattern.captures_iter(&entry.raw).any(|captures| {
            captures
                .get(1)
                .or_else(|| captures.get(0))
                .is_some_and(|capture| capture.as_str() == request_id)
        });
    }

    extract_request_identifiers(entry)
        .iter()
        .any(|identifier| identifier.value == request_id)
}

#[cfg(test)]
mod tests {
    use super::build_request_trail;
    use crate::LogStore;

    #[test]
    fn sorts_matching_json_events_and_keeps_undated_entries_separate() {
        let mut store = LogStore::new();
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-10T10:00:03Z","level":"INFO","request_id":"r-7","message":"done"}"#,
        );
        store.append_line(
            "worker.log",
            1,
            r#"{"timestamp":"2026-12-10T10:00:01Z","level":"WARN","trace_id":"r-7","message":"started"}"#,
        );
        store.append_line(
            "queue.log",
            1,
            r#"{"request_id":"r-7","message":"timestamp unavailable"}"#,
        );
        store.append_line(
            "api.log",
            2,
            r#"{"timestamp":"2026-12-10T10:00:02Z","request_id":"other","message":"unrelated"}"#,
        );

        let trail = build_request_trail(&store, "r-7", None).unwrap();

        assert_eq!(
            trail
                .events
                .iter()
                .map(|event| (event.source.as_str(), event.line_number))
                .collect::<Vec<_>>(),
            vec![("worker.log", 1), ("api.log", 1)]
        );
        assert_eq!(trail.events[0].interval_seconds, None);
        assert_eq!(trail.events[1].interval_seconds, Some(2.0));
        assert_eq!(
            trail.observed_time_span,
            Some(super::ObservedTimeSpan {
                start: "2026-12-10T10:00:01Z".to_string(),
                end: "2026-12-10T10:00:03Z".to_string(),
                duration_seconds: 2.0,
            })
        );
        assert_eq!(trail.undated_events.len(), 1);
        assert_eq!(trail.undated_events[0].source, "queue.log");
    }

    #[test]
    fn extracts_a_custom_text_identifier() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "request=custom-4 INFO accepted");
        store.append_line("api.log", 2, "request=custom-40 INFO other");

        let trail = build_request_trail(&store, "custom-4", Some(r"request=([a-z0-9-]+)")).unwrap();

        assert_eq!(trail.events.len(), 0);
        assert_eq!(trail.undated_events.len(), 1);
        assert_eq!(trail.undated_events[0].line_number, 1);
    }

    #[test]
    fn preserves_input_order_for_equal_and_unparseable_timestamps() {
        let mut store = LogStore::new();
        store.append_line(
            "worker.log",
            2,
            r#"{"timestamp":"2026-12-10T10:00:01Z","request_id":"r-7","message":"first"}"#,
        );
        store.append_line(
            "api.log",
            1,
            r#"{"timestamp":"2026-12-10T10:00:01Z","request_id":"r-7","message":"second"}"#,
        );
        store.append_line("worker.log", 3, r#"{"request_id":"r-7","message":"third"}"#);
        store.append_line("api.log", 4, r#"{"request_id":"r-7","message":"fourth"}"#);

        let trail = build_request_trail(&store, "r-7", None).unwrap();

        assert_eq!(
            trail
                .events
                .iter()
                .map(|event| event.message.as_str())
                .collect::<Vec<_>>(),
            vec!["first", "second"]
        );
        assert_eq!(
            trail
                .undated_events
                .iter()
                .map(|event| event.message.as_str())
                .collect::<Vec<_>>(),
            vec!["third", "fourth"]
        );
    }
}
