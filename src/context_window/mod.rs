//! Context windows anchored to an original source file and line number.

use crate::{LogEntry, LogStore};

/// Returns the entries around a source line, keeping the source's original line numbers.
///
/// The returned window includes the requested line. Callers can identify and highlight it
/// by matching both `source` and `line_number`.
pub fn context_for_line<'a>(
    store: &'a LogStore,
    source: &str,
    line_number: usize,
    before: usize,
    after: usize,
) -> Option<Vec<&'a LogEntry>> {
    let target = store
        .entries
        .iter()
        .find(|entry| entry.source == source && entry.line_number == line_number)?;
    let start_line = line_number.saturating_sub(before);
    let end_line = line_number.saturating_add(after);

    Some(
        store
            .entries
            .iter()
            .filter(|entry| {
                entry.source == target.source
                    && (start_line..=end_line).contains(&entry.line_number)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::context_for_line;
    use crate::LogStore;

    #[test]
    fn returns_requested_source_lines_and_requires_a_target() {
        let mut store = LogStore::new();
        store.append_line("api.log", 1, "INFO request received");
        store.append_line("worker.log", 2, "WARN queue delayed");
        store.append_line("api.log", 2, "ERROR database unavailable");
        store.append_line("api.log", 3, "INFO request recovered");
        store.append_line("api.log", 4, "INFO ready");

        let window = context_for_line(&store, "api.log", 2, 1, 1).unwrap();
        let lines = window
            .iter()
            .map(|entry| (entry.source.as_str(), entry.line_number, entry.raw.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            lines,
            vec![
                ("api.log", 1, "INFO request received"),
                ("api.log", 2, "ERROR database unavailable"),
                ("api.log", 3, "INFO request recovered"),
            ]
        );
        assert!(context_for_line(&store, "api.log", 9, 1, 1).is_none());
    }
}
