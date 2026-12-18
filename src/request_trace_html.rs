use crate::multiline_events::MultilineEvent;
use crate::request_trail::{RequestEvent, RequestTrail};
use std::collections::HashSet;

pub fn render_request_trail_html(trail: &RequestTrail, stacktraces: &[MultilineEvent]) -> String {
    let sources = source_names(trail);
    let mut html = String::from(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>请求轨迹离线报告</title><style>",
    );
    html.push_str(STYLES);
    html.push_str("</style></head><body><main class=\"page\"><header class=\"page-header\"><p class=\"eyebrow\">LOGLOOM · 离线报告</p><h1>请求轨迹</h1><p class=\"request-id\">请求编号：<code>");
    html.push_str(&escape_html(&trail.request_id));
    html.push_str("</code></p>");

    if let Some(span) = &trail.observed_time_span {
        html.push_str("<p class=\"time-span\">观测时间：<time>");
        html.push_str(&escape_html(&span.start));
        html.push_str("</time> 至 <time>");
        html.push_str(&escape_html(&span.end));
        html.push_str("</time> · 持续 ");
        html.push_str(&escape_html(&format!("{} 秒", span.duration_seconds)));
        html.push_str("</p>");
    }

    html.push_str("</header><section class=\"toolbar\" aria-label=\"报告筛选\"><label>文本搜索<input id=\"request-search\" type=\"search\" placeholder=\"搜索时间、来源、消息或原始记录\" autocomplete=\"off\"></label><label>来源筛选<select id=\"source-filter\"><option value=\"\">所有来源</option>");
    for source in &sources {
        html.push_str("<option value=\"");
        html.push_str(&escape_html(source));
        html.push_str("\">");
        html.push_str(&escape_html(source));
        html.push_str("</option>");
    }
    html.push_str("</select></label><p id=\"visible-count\" aria-live=\"polite\"></p></section><p id=\"no-results\" hidden>没有符合筛选条件的记录。</p>");

    render_section(
        &mut html,
        "dated-events",
        "有时间记录",
        &trail.events,
        true,
        stacktraces,
    );
    render_section(
        &mut html,
        "undated-events",
        "无时间记录",
        &trail.undated_events,
        false,
        stacktraces,
    );

    html.push_str("</main><script>");
    html.push_str(SCRIPT);
    html.push_str("</script></body></html>");
    html
}

fn source_names(trail: &RequestTrail) -> Vec<String> {
    let mut seen = HashSet::new();
    trail
        .events
        .iter()
        .chain(&trail.undated_events)
        .map(|event| source_filename(&event.source).to_string())
        .filter(|source| seen.insert(source.clone()))
        .collect()
}

fn source_filename(source: &str) -> &str {
    source
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or("（未知来源）")
}

fn render_section(
    output: &mut String,
    id: &str,
    title: &str,
    events: &[RequestEvent],
    dated: bool,
    stacktraces: &[MultilineEvent],
) {
    output.push_str("<section id=\"");
    output.push_str(id);
    output.push_str("\" class=\"request-section\"><div class=\"section-heading\"><h2>");
    output.push_str(title);
    output.push_str("</h2><span class=\"section-count\">");
    output.push_str(&events.len().to_string());
    output.push_str(" 条</span></div>");

    if events.is_empty() {
        output.push_str("<p class=\"section-empty\">暂无记录</p>");
    } else {
        for event in events {
            render_event(output, event, dated, stacktraces);
        }
    }

    output.push_str("</section>");
}

fn render_event(
    output: &mut String,
    event: &RequestEvent,
    dated: bool,
    stacktraces: &[MultilineEvent],
) {
    let source = source_filename(&event.source);
    let stacktrace = stacktraces.iter().find(|stacktrace| {
        stacktrace.source == event.source
            && event.line_number.checked_add(1) == Some(stacktrace.start_line)
            && event.level.as_deref().is_some_and(|level| {
                matches!(
                    level.to_ascii_uppercase().as_str(),
                    "ERROR" | "FATAL" | "CRITICAL"
                )
            })
    });
    output.push_str("<article class=\"request-event\" data-source=\"");
    output.push_str(&escape_html(source));
    output.push_str("\"><header class=\"event-header\"><div class=\"event-primary\"><strong class=\"event-time\">");
    if dated {
        output.push_str(
            &event
                .timestamp
                .as_deref()
                .map(escape_html)
                .unwrap_or_else(|| "（时间未知）".to_string()),
        );
    } else {
        output.push_str("（时间未知）");
    }
    output.push_str("</strong><span class=\"event-source\">");
    output.push_str(&escape_html(source));
    output.push_str("</span><span class=\"event-line\">第 ");
    output.push_str(&event.line_number.to_string());
    output.push_str(" 行</span>");
    if let Some(level) = &event.level {
        output.push_str("<span class=\"event-level\">");
        output.push_str(&escape_html(level));
        output.push_str("</span>");
    }
    if let Some(interval) = event.interval_seconds {
        output.push_str("<span class=\"event-interval\">距上一条 ");
        output.push_str(&escape_html(&format!("{} 秒", interval)));
        output.push_str("</span>");
    }
    output.push_str("</div>");
    if !event.message.is_empty() {
        output.push_str("<p class=\"event-message\">");
        output.push_str(&escape_html(&event.message));
        output.push_str("</p>");
    }
    output.push_str("</header><details><summary>展开原始记录</summary><pre class=\"event-raw\">");
    output.push_str(&escape_html(&event.raw));
    output.push_str("</pre></details>");
    if let Some(stacktrace) = stacktrace {
        output.push_str("<details class=\"event-stacktrace\"><summary>展开完整错误堆栈（原始行 ");
        output.push_str(&stacktrace.start_line.to_string());
        output.push('–');
        output.push_str(&stacktrace.end_line.to_string());
        output.push_str("）</summary><pre class=\"stacktrace-raw\">");
        output.push_str(&escape_html(&stacktrace.raw));
        output.push_str("</pre></details>");
    }
    output.push_str("</article>");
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

const STYLES: &str = r#"
:root{color-scheme:light;--ink:#172033;--muted:#64748b;--line:#dbe3ee;--panel:#fff;--canvas:#f3f6fb;--accent:#2563eb;--code:#f1f5f9}
*{box-sizing:border-box}
body{margin:0;background:var(--canvas);color:var(--ink);font:16px/1.55 system-ui,-apple-system,"Segoe UI",sans-serif}
.page{max-width:1040px;margin:0 auto;padding:32px 20px 64px}
.page-header{margin-bottom:24px}.eyebrow{margin:0 0 6px;color:var(--accent);font-size:12px;font-weight:700;letter-spacing:.12em}
h1,h2,p{margin-top:0}.page-header h1{margin-bottom:4px;font-size:32px}.request-id{color:var(--muted)}code{padding:2px 6px;border-radius:5px;background:var(--code);overflow-wrap:anywhere}
.time-span{color:var(--muted);font-size:14px}.toolbar{position:sticky;top:0;z-index:1;display:flex;align-items:end;gap:14px;flex-wrap:wrap;margin:20px 0;padding:14px;border:1px solid var(--line);border-radius:12px;background:rgba(255,255,255,.96);box-shadow:0 4px 16px #1720330a}
.toolbar label{display:grid;gap:5px;min-width:min(280px,100%);color:var(--muted);font-size:13px;font-weight:600}.toolbar input,.toolbar select{min-height:40px;padding:8px 10px;border:1px solid #cbd5e1;border-radius:7px;background:#fff;color:var(--ink);font:inherit}
#visible-count{margin:0 0 3px auto;color:var(--muted);font-size:13px}.request-section{margin-top:28px}.section-heading{display:flex;align-items:center;gap:12px;margin-bottom:12px}.section-heading h2{margin:0;font-size:20px}.section-count{color:var(--muted);font-size:13px}.section-empty,#no-results{padding:16px;border:1px dashed var(--line);border-radius:10px;color:var(--muted);background:var(--panel)}
.request-event{margin:10px 0;padding:16px 18px;border:1px solid var(--line);border-radius:12px;background:var(--panel);box-shadow:0 2px 8px #17203308}.event-primary{display:flex;align-items:center;gap:8px;flex-wrap:wrap}.event-time{font-variant-numeric:tabular-nums}.event-source,.event-line,.event-level,.event-interval{padding:2px 8px;border-radius:99px;background:var(--code);color:#475569;font-size:12px;overflow-wrap:anywhere}.event-level{background:#eff6ff;color:#1d4ed8}.event-message{margin:9px 0 0;overflow-wrap:anywhere}.request-event details{margin-top:12px}.request-event summary{color:var(--accent);cursor:pointer;font-size:13px;font-weight:600}.event-raw{margin:9px 0 0;padding:13px;overflow:auto;border-radius:8px;background:#0f172a;color:#e2e8f0;font:13px/1.6 ui-monospace,SFMono-Regular,Consolas,monospace;white-space:pre-wrap;overflow-wrap:anywhere;tab-size:4}
[hidden]{display:none!important}
@media(max-width:600px){.page{padding:22px 12px 42px}.page-header h1{font-size:27px}.toolbar{position:static}.toolbar label{min-width:100%}#visible-count{margin-left:0}}
"#;

const SCRIPT: &str = r#"
(() => {
  const search = document.querySelector('#request-search');
  const sourceFilter = document.querySelector('#source-filter');
  const cards = [...document.querySelectorAll('.request-event')];
  const sections = [...document.querySelectorAll('.request-section')];
  const count = document.querySelector('#visible-count');
  const noResults = document.querySelector('#no-results');
  const total = cards.length;
  const update = () => {
    const query = search.value.trim().toLocaleLowerCase();
    const source = sourceFilter.value;
    let visible = 0;
    for (const card of cards) {
      const matchesText = card.textContent.toLocaleLowerCase().includes(query);
      const matchesSource = !source || card.dataset.source === source;
      card.hidden = !(matchesText && matchesSource);
      if (!card.hidden) visible += 1;
    }
    for (const section of sections) {
      const sectionCards = [...section.querySelectorAll('.request-event')];
      section.hidden = sectionCards.length > 0 && sectionCards.every(card => card.hidden);
    }
    count.textContent = `显示 ${visible} / ${total} 条`;
    noResults.hidden = visible !== 0;
  };
  search.addEventListener('input', update);
  sourceFilter.addEventListener('change', update);
  update();
})();
"#;

#[cfg(test)]
mod tests {
    use super::render_request_trail_html;
    use crate::multiline_events::{EventKind, EventLine, MultilineEvent};
    use crate::request_trail::{RequestEvent, RequestTrail};
    use std::collections::BTreeMap;

    fn event(source: &str, line_number: usize, timestamp: Option<&str>, raw: &str) -> RequestEvent {
        RequestEvent {
            id: line_number,
            source: source.to_string(),
            line_number,
            timestamp: timestamp.map(str::to_string),
            level: Some("INFO".to_string()),
            message: raw.lines().next().unwrap_or_default().to_string(),
            raw: raw.to_string(),
            fields: BTreeMap::new(),
            interval_seconds: None,
        }
    }

    #[test]
    fn renders_sorted_groups_raw_multiline_text_and_safe_controls() {
        let trail = RequestTrail {
            request_id: "req-<7>".to_string(),
            events: vec![event(
                "/private/logs/api.log",
                8,
                Some("2026-12-18T10:00:00Z"),
                "<script>alert(1)</script>\nsecond & line",
            )],
            undated_events: vec![event("C:\\private\\worker.log", 3, None, "no timestamp")],
            observed_time_span: None,
        };

        let html = render_request_trail_html(&trail, &[]);

        assert!(html.find("2026-12-18T10:00:00Z").unwrap() < html.find("no timestamp").unwrap());
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;\nsecond &amp; line"));
        assert!(!html.contains("/private/logs/api.log"));
        assert!(!html.contains("C:\\private\\worker.log"));
        assert!(html.contains("api.log"));
        assert!(html.contains("worker.log"));
        assert!(html.contains("<details><summary>展开原始记录</summary>"));
        assert!(html.contains("id=\"request-search\""));
        assert!(html.contains("id=\"source-filter\""));
        assert!(html.contains("id=\"dated-events\""));
        assert!(html.contains("id=\"undated-events\""));
        assert!(html
            .contains("const matchesText = card.textContent.toLocaleLowerCase().includes(query);"));
        assert!(html.contains("const matchesSource = !source || card.dataset.source === source;"));
        assert!(html.contains("card.hidden = !(matchesText && matchesSource);"));
    }

    #[test]
    fn source_filename_handles_both_path_separators_and_empty_sources() {
        let trail = RequestTrail {
            request_id: "r".to_string(),
            events: vec![
                event("/", 1, None, "root"),
                event("folder\\file.log", 2, None, "ok"),
            ],
            undated_events: Vec::new(),
            observed_time_span: None,
        };

        let html = render_request_trail_html(&trail, &[]);

        assert!(html.contains("（未知来源）"));
        assert!(html.contains("file.log"));
    }

    #[test]
    fn attaches_adjacent_error_stack_and_escapes_its_full_text() {
        let trail = RequestTrail {
            request_id: "req-7".to_string(),
            events: vec![RequestEvent {
                id: 1,
                source: "/private/api.log".to_string(),
                line_number: 8,
                timestamp: Some("2026-12-18T10:00:00Z".to_string()),
                level: Some("ERROR".to_string()),
                message: "请求失败".to_string(),
                raw: r#"{"level":"ERROR","request_id":"req-7"}"#.to_string(),
                fields: BTreeMap::new(),
                interval_seconds: None,
            }],
            undated_events: Vec::new(),
            observed_time_span: None,
        };
        let stacktraces = vec![MultilineEvent {
            kind: EventKind::PythonTraceback,
            source: "/private/api.log".to_string(),
            start_line: 9,
            end_line: 11,
            raw: "Traceback (most recent call last):\n  File \"api.py\", line 9\nValueError: <bad> & unsafe".to_string(),
            summary: "ValueError: <bad> & unsafe".to_string(),
            error_type: "ValueError".to_string(),
            lines: vec![
                EventLine {
                    line_number: 9,
                    text: "Traceback (most recent call last):".to_string(),
                },
                EventLine {
                    line_number: 10,
                    text: "  File \"api.py\", line 9".to_string(),
                },
                EventLine {
                    line_number: 11,
                    text: "ValueError: <bad> & unsafe".to_string(),
                },
            ],
        }];

        let html = render_request_trail_html(&trail, &stacktraces);

        assert!(html.contains("展开完整错误堆栈（原始行 9–11）"));
        assert!(html.contains("ValueError: &lt;bad&gt; &amp; unsafe"));
        assert!(!html.contains("/private/api.log"));
    }
}
