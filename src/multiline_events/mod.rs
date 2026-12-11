//! 多行异常堆栈识别。
//!
//! 这个模块只负责从已经读取的原始行中找出 Python 和 Java 的堆栈事件。
//! 每个事件保留输入行号和原文，调用方可以据此把事件映射回日志列表或搜索结果。

use regex::Regex;
use serde::Serialize;
use std::sync::OnceLock;

/// 识别出的堆栈类型。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    PythonTraceback,
    JavaException,
}

/// 事件中的一行原始日志。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct EventLine {
    pub line_number: usize,
    pub text: String,
}

/// 一段完整的 Python 或 Java 异常堆栈。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MultilineEvent {
    pub kind: EventKind,
    pub source: String,
    pub start_line: usize,
    pub end_line: usize,
    /// 用换行符拼接的完整原文，便于网页展开和复制。
    pub raw: String,
    /// 用于列表折叠展示的最后一条异常摘要（Java 使用首条异常摘要）。
    pub summary: String,
    /// 摘要中的异常类型，例如 `ValueError` 或 `java.lang.NullPointerException`。
    pub error_type: String,
    pub lines: Vec<EventLine>,
}

impl MultilineEvent {
    /// 返回事件中包含的原始行数。
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }
}

/// 从行号为 1 开始的原始文本中识别堆栈事件。
pub fn detect_events(lines: &[String]) -> Vec<MultilineEvent> {
    let numbered = lines
        .iter()
        .enumerate()
        .map(|(index, text)| (index + 1, text.clone()))
        .collect::<Vec<_>>();
    detect_numbered_events("", &numbered)
}

/// 从指定来源和行号的原始文本中识别堆栈事件。
pub fn detect_events_with_source(
    source: impl Into<String>,
    lines: &[String],
) -> Vec<MultilineEvent> {
    let numbered = lines
        .iter()
        .enumerate()
        .map(|(index, text)| (index + 1, text.clone()))
        .collect::<Vec<_>>();
    detect_numbered_events(source, &numbered)
}

/// 识别已经带有原始行号的文本。行号可以不连续，适合从日志存储层直接调用。
pub fn detect_numbered_events(
    source: impl Into<String>,
    lines: &[(usize, String)],
) -> Vec<MultilineEvent> {
    let source = source.into();
    let mut events = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        if is_python_start(&lines[index].1) {
            if let Some((event, next)) = parse_python_event(&source, lines, index) {
                events.push(event);
                index = next;
                continue;
            }
        }
        if is_java_start(&lines[index].1) {
            if let Some((event, next)) = parse_java_event(&source, lines, index) {
                events.push(event);
                index = next;
                continue;
            }
        }
        index += 1;
    }
    events
}

fn parse_python_event(
    source: &str,
    lines: &[(usize, String)],
    start: usize,
) -> Option<(MultilineEvent, usize)> {
    let mut index = start;
    let mut seen_frame = false;
    let mut summaries = Vec::new();
    let mut chain_continuation = false;

    while index < lines.len() {
        let text = &lines[index].1;
        let trimmed = text.trim();
        if index != start && is_python_start(text) {
            // Python 的异常链可能再次打印 Traceback，仍属于同一个事件。
            if !summaries.is_empty() && !chain_continuation {
                break;
            }
            index += 1;
            continue;
        }
        if is_python_frame(text) {
            seen_frame = true;
            index += 1;
            continue;
        }
        if let Some(exception_type) = exception_type(text) {
            // 只把看起来像异常摘要的行当成结束标志，避免把普通日志误并入事件。
            if is_python_summary(trimmed, &exception_type) {
                if !summaries.is_empty() && !chain_continuation {
                    break;
                }
                summaries.push((text.clone(), exception_type));
                chain_continuation = false;
                index += 1;
                continue;
            }
        }
        if is_python_chain_marker(trimmed) {
            chain_continuation = true;
            index += 1;
            continue;
        }
        if index == start {
            index += 1;
            continue;
        }

        // 帧和摘要之间通常是缩进的源码行；异常摘要之后只接受缩进行，
        // 以免吞掉下一条带时间戳的普通日志。
        if trimmed.is_empty() || text.starts_with(' ') || text.starts_with('\t') {
            index += 1;
            continue;
        }
        break;
    }

    if !seen_frame || summaries.is_empty() {
        return None;
    }
    let end = index.saturating_sub(1);
    let event_lines = lines[start..=end]
        .iter()
        .map(|(line_number, text)| EventLine {
            line_number: *line_number,
            text: text.clone(),
        })
        .collect::<Vec<_>>();
    let (summary, error_type) = summaries.last().cloned().expect("summaries checked above");
    Some((
        build_event(
            EventKind::PythonTraceback,
            source,
            event_lines,
            summary,
            error_type,
        ),
        index,
    ))
}

fn parse_java_event(
    source: &str,
    lines: &[(usize, String)],
    start: usize,
) -> Option<(MultilineEvent, usize)> {
    let first = lines[start].1.trim();
    let explicit_root = java_root_exception_type(first).is_some();
    let mut index = start + 1;
    let mut seen_frame = false;
    while index < lines.len() {
        let text = &lines[index].1;
        let trimmed = text.trim();
        if is_java_frame(trimmed) {
            seen_frame = true;
            index += 1;
            continue;
        }
        if is_java_nested_summary(trimmed)
            || is_java_suppressed(trimmed)
            || is_java_more(trimmed)
            || trimmed.is_empty()
        {
            index += 1;
            continue;
        }
        break;
    }

    if !seen_frame && !explicit_root {
        return None;
    }
    let end = index.saturating_sub(1);
    let event_lines = lines[start..=end]
        .iter()
        .map(|(line_number, text)| EventLine {
            line_number: *line_number,
            text: text.clone(),
        })
        .collect::<Vec<_>>();
    let summary = lines[start].1.clone();
    let error_type =
        java_root_exception_type(&summary).unwrap_or_else(|| summary.trim().to_string());
    Some((
        build_event(
            EventKind::JavaException,
            source,
            event_lines,
            summary,
            error_type,
        ),
        index,
    ))
}

fn build_event(
    kind: EventKind,
    source: &str,
    lines: Vec<EventLine>,
    summary: String,
    error_type: String,
) -> MultilineEvent {
    let start_line = lines.first().map_or(0, |line| line.line_number);
    let end_line = lines.last().map_or(start_line, |line| line.line_number);
    let raw = lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    MultilineEvent {
        kind,
        source: source.to_string(),
        start_line,
        end_line,
        raw,
        summary,
        error_type,
        lines,
    }
}

fn is_python_start(line: &str) -> bool {
    line.trim_start()
        .starts_with("Traceback (most recent call last):")
}

fn is_python_frame(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("File \"") && trimmed.contains(", line ")
}

fn is_python_chain_marker(line: &str) -> bool {
    line.starts_with("During handling of the above exception")
        || line.starts_with("The above exception was the direct cause")
}

fn is_python_summary(line: &str, exception_type: &str) -> bool {
    // Python 摘要通常位于行首，类型名以 Error/Exception 等结尾；
    // 这里允许模块限定名和自定义的 Failure/Problem 类型。
    line.starts_with(exception_type)
        && (line.len() == exception_type.len() || line[exception_type.len()..].starts_with(':'))
}

fn is_java_start(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with("Caused by:")
        || trimmed.starts_with("Suppressed:")
        || is_java_frame(trimmed)
        || is_java_more(trimmed)
    {
        return false;
    }
    java_root_exception_type(trimmed).is_some()
}

fn is_java_frame(line: &str) -> bool {
    line.starts_with("at ") || line.starts_with("native ")
}

fn is_java_nested_summary(line: &str) -> bool {
    line.strip_prefix("Caused by:")
        .is_some_and(|summary| java_exception_type_at_start(summary.trim_start()).is_some())
}

fn is_java_suppressed(line: &str) -> bool {
    line.starts_with("Suppressed:")
}

fn is_java_more(line: &str) -> bool {
    static MORE: OnceLock<Regex> = OnceLock::new();
    MORE.get_or_init(|| Regex::new(r"^\.\.\.\s+\d+\s+more$").expect("valid Java frame regex"))
        .is_match(line)
}

fn exception_type(line: &str) -> Option<String> {
    static EXCEPTION: OnceLock<Regex> = OnceLock::new();
    let regex = EXCEPTION.get_or_init(|| {
        Regex::new(
            r"(?P<type>(?:[A-Za-z_$][A-Za-z0-9_$]*\.)*[A-Za-z_$][A-Za-z0-9_$]*(?:Exception|Error|Throwable|Failure|Fault|Problem|Warning|Interrupt|Exit|Signal|Assertion|Timeout|Cancelled|Panic))(?::|\s|$)",
        )
        .expect("valid exception type regex")
    });
    regex
        .captures(line)
        .and_then(|captures| captures.name("type"))
        .map(|capture| capture.as_str().to_string())
}

fn java_root_exception_type(line: &str) -> Option<String> {
    if let Some(thread) = line.strip_prefix("Exception in thread ") {
        let thread = thread.strip_prefix('"')?;
        let (_, exception) = thread.split_once('"')?;
        return java_exception_type_at_start(exception.trim_start());
    }
    java_exception_type_at_start(line)
}

fn java_exception_type_at_start(line: &str) -> Option<String> {
    let exception = exception_type(line)?;
    line.starts_with(&exception).then_some(exception)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_traceback_keeps_lines_and_uses_final_summary() {
        let lines = vec![
            "INFO before".to_string(),
            "Traceback (most recent call last):".to_string(),
            "  File \"worker.py\", line 8, in run".to_string(),
            "    return parse(value)".to_string(),
            "  File \"parser.py\", line 3, in parse".to_string(),
            "    raise ValueError(\"bad value\")".to_string(),
            "ValueError: bad value".to_string(),
            "INFO after".to_string(),
        ];
        let events = detect_events(&lines);
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.kind, EventKind::PythonTraceback);
        assert_eq!((event.start_line, event.end_line), (2, 7));
        assert_eq!(event.error_type, "ValueError");
        assert_eq!(event.summary, "ValueError: bad value");
        assert!(event.raw.contains("return parse(value)"));
        assert_eq!(event.line_count(), 6);
    }

    #[test]
    fn python_chained_exceptions_remain_one_event() {
        let lines = vec![
            "Traceback (most recent call last):".to_string(),
            "  File \"worker.py\", line 8, in run".to_string(),
            "ValueError: invalid input".to_string(),
            "The above exception was the direct cause of the following exception:".to_string(),
            "Traceback (most recent call last):".to_string(),
            "  File \"worker.py\", line 9, in run".to_string(),
            "RuntimeError: request failed".to_string(),
            "INFO done".to_string(),
        ];
        let events = detect_events(&lines);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].end_line, 7);
        assert_eq!(events[0].error_type, "RuntimeError");
        assert!(events[0].raw.contains("ValueError: invalid input"));
    }

    #[test]
    fn java_exception_includes_causes_and_original_numbers() {
        let lines = vec![
            "2026-12-11 INFO request started".to_string(),
            "java.lang.IllegalStateException: request failed".to_string(),
            "\tat app.Service.run(Service.java:42)".to_string(),
            "\t... 2 more".to_string(),
            "Caused by: java.io.IOException: closed".to_string(),
            "\tat app.Client.read(Client.java:17)".to_string(),
            "2026-12-11 INFO request finished".to_string(),
        ];
        let numbered = lines
            .iter()
            .enumerate()
            .map(|(index, text)| (index + 11, text.clone()))
            .collect::<Vec<_>>();
        let events = detect_numbered_events("app.log", &numbered);
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.kind, EventKind::JavaException);
        assert_eq!((event.start_line, event.end_line), (12, 16));
        assert_eq!(event.error_type, "java.lang.IllegalStateException");
        assert_eq!(event.source, "app.log");
        assert!(event.raw.contains("java.io.IOException: closed"));
        assert_eq!(event.lines[2].line_number, 14);
    }

    #[test]
    fn separate_java_stacks_are_not_merged() {
        let lines = vec![
            "java.lang.IllegalArgumentException: first".to_string(),
            "    at one.Main.run(Main.java:1)".to_string(),
            "INFO ordinary".to_string(),
            "Exception in thread \"main\" java.lang.NullPointerException".to_string(),
            "    at two.Main.run(Main.java:2)".to_string(),
        ];
        let events = detect_events(&lines);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].start_line, 1);
        assert_eq!(events[0].end_line, 2);
        assert_eq!(events[1].start_line, 4);
        assert_eq!(events[1].end_line, 5);
    }

    #[test]
    fn timestamped_log_containing_exception_name_is_not_a_java_stack() {
        let lines = vec![
            "2026-12-11 10:30:00.125 ERROR retry scheduled after DatabaseException: pool busy"
                .to_string(),
            "2026-12-11 10:30:01.250 INFO retry completed".to_string(),
        ];
        assert!(detect_events(&lines).is_empty());
    }
}
