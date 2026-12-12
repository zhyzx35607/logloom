use crate::{
    request_trail::{build_request_trail_from_entries, RequestTrail},
    LogEntry, LogStore,
};
use regex::Regex;
use std::sync::OnceLock;

pub fn build_request_thread(store: &LogStore, field: &str, value: &str) -> RequestTrail {
    let entries = store
        .entries
        .iter()
        .filter(|entry| matches_field_value(entry, field, value));
    build_request_trail_from_entries(value, entries)
}

fn matches_field_value(entry: &LogEntry, field: &str, value: &str) -> bool {
    let json_field_matches = entry.fields.iter().any(|(name, field_value)| {
        let name_matches = name.eq_ignore_ascii_case(field)
            || (!field.contains('.')
                && name
                    .rsplit('.')
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case(field)));
        name_matches && field_value == value
    });
    if json_field_matches {
        return true;
    }

    if serde_json::from_str::<serde_json::Value>(&entry.raw).is_ok() {
        return false;
    }

    text_field_value_regex()
        .captures_iter(&entry.raw)
        .any(|captures| {
            captures
                .name("key")
                .is_some_and(|key| key.as_str().eq_ignore_ascii_case(field))
                && captures
                    .name("double")
                    .or_else(|| captures.name("single"))
                    .or_else(|| captures.name("bare"))
                    .is_some_and(|captured_value| captured_value.as_str() == value)
        })
}

fn text_field_value_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r#"(?i)(?:^|[\s,;\[\{\(])(?P<key>[[:alpha:]_][[:alnum:]_.-]*)\s*[:=]\s*(?:\"(?P<double>[^\"]*)\"|'(?P<single>[^']*)'|(?P<bare>[^\s,;\}\]\)]+))"#,
        )
        .expect("字段键值匹配规则是固定有效的正则表达式")
    })
}

#[cfg(test)]
mod tests {
    use super::build_request_thread;
    use crate::LogStore;

    #[test]
    fn matches_exact_json_and_text_field_values_without_substrings() {
        let mut store = LogStore::new();
        store.append_line(
            "api.jsonl",
            1,
            r#"{"context":{"request_id":"req-001"},"timestamp":"2026-12-10T10:00:00Z"}"#,
        );
        store.append_line(
            "worker.log",
            1,
            "2026-12-10T10:00:02Z INFO request_id='req-001' accepted",
        );
        store.append_line("api.jsonl", 2, r#"{"request_id":"req-0010"}"#);
        store.append_line("worker.log", 2, "INFO request_id=req-0010 accepted");
        store.append_line("message.jsonl", 1, r#"{"message":"request_id=req-001"}"#);
        store.append_line(
            "other.log",
            1,
            "INFO message mentions req-001 without a key",
        );

        let thread = build_request_thread(&store, "request_id", "req-001");

        assert_eq!(thread.events.len(), 2);
        assert_eq!(thread.undated_events.len(), 0);
        assert_eq!(
            thread
                .events
                .iter()
                .map(|event| event.source.as_str())
                .collect::<Vec<_>>(),
            vec!["api.jsonl", "worker.log"]
        );
    }

    #[test]
    fn supports_colon_pairs_and_uses_only_parseable_timestamps_for_span() {
        let mut store = LogStore::new();
        store.append_line(
            "first.log",
            1,
            r#"{"timestamp":"2026-12-10T10:00:01Z","request_id":"req-8","duration_seconds":900}"#,
        );
        store.append_line(
            "last.log",
            1,
            "2026-12-10T10:00:04Z INFO request_id: \"req-8\" done duration=3",
        );
        store.append_line("undated.log", 1, "request_id:req-8 duration_seconds=999");

        let thread = build_request_thread(&store, "request_id", "req-8");
        let span = thread.observed_time_span.unwrap();

        assert_eq!(span.start, "2026-12-10T10:00:01Z");
        assert_eq!(span.end, "2026-12-10T10:00:04Z");
        assert_eq!(span.duration_seconds, 3.0);
        assert_eq!(thread.undated_events.len(), 1);
    }
}
