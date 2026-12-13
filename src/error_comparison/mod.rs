//! 错误日志比较的轻量封装。

use crate::run_comparison::{compare_entries_with_sources, RunComparison};
use crate::LogEntry;

/// 比较基线与候选错误日志，并保留两侧的原始日志行和计数。
pub fn compare_error_entries(
    left: &[LogEntry],
    right: &[LogEntry],
    baseline: impl Into<String>,
    candidate: impl Into<String>,
    normalize_dynamic: bool,
) -> RunComparison {
    compare_entries_with_sources(left, right, baseline, candidate, normalize_dynamic)
}

/// 返回候选计数减去基线计数的变化量，超出 `i64` 范围时饱和。
pub fn occurrence_delta(left_count: usize, right_count: usize) -> i64 {
    match right_count.cmp(&left_count) {
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => i64::try_from(right_count - left_count).unwrap_or(i64::MAX),
        std::cmp::Ordering::Less => {
            i64::try_from(left_count - right_count).map_or(i64::MIN, |delta| -delta)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{compare_error_entries, occurrence_delta};
    use crate::run_comparison::ChangeKind;
    use crate::LogStore;

    #[test]
    fn occurrence_delta_reports_candidate_count_change() {
        assert_eq!(occurrence_delta(2, 5), 3);
        assert_eq!(occurrence_delta(5, 2), -3);
    }

    #[test]
    fn comparison_preserves_original_message_and_occurrences() {
        let raw_line =
            r#"{"timestamp":"2026-12-10T09:00:01Z","level":"ERROR","msg":"Connection failed"}"#;
        let mut left_store = LogStore::new();
        left_store.append_line("baseline.log", 7, raw_line);
        left_store.append_line("baseline.log", 8, raw_line);

        let mut right_store = LogStore::new();
        for line_number in 1..=5 {
            right_store.append_line("candidate.log", line_number, raw_line);
        }

        let comparison = compare_error_entries(
            &left_store.entries,
            &right_store.entries,
            "baseline.log",
            "candidate.log",
            false,
        );

        assert_eq!(comparison.left_source, "baseline.log");
        assert_eq!(comparison.right_source, "candidate.log");
        assert_eq!(comparison.groups.len(), 1);
        let group = &comparison.groups[0];
        assert_eq!(group.kind, ChangeKind::Increased);
        assert_eq!(group.message, "Connection failed");
        assert_eq!(group.left_count, 2);
        assert_eq!(group.right_count, 5);
        assert_eq!(group.left_entries.len(), 2);
        assert_eq!(group.right_entries.len(), 5);
        assert_eq!(group.left_entries[0].raw, raw_line);
        assert_eq!(group.right_entries[4].line_number, 5);
    }
}
