use crate::LogEntry;

const CSV_HEADER: &str = "id,source,line_number,timestamp,level,message,raw,fields\n";

pub fn render_jsonl(entries: &[&LogEntry]) -> Result<String, serde_json::Error> {
    let mut output = String::new();
    for entry in entries {
        output.push_str(&serde_json::to_string(entry)?);
        output.push('\n');
    }
    Ok(output)
}

pub fn render_csv(entries: &[&LogEntry]) -> String {
    let mut output = String::from(CSV_HEADER);
    for entry in entries {
        let fields = serde_json::to_string(&entry.fields)
            .expect("serializing a string-keyed map to JSON cannot fail");
        let row = [
            entry.id.to_string(),
            entry.source.clone(),
            entry.line_number.to_string(),
            entry.timestamp.as_deref().unwrap_or_default().to_string(),
            entry.level.as_deref().unwrap_or_default().to_string(),
            entry.message.clone(),
            entry.raw.clone(),
            fields,
        ];

        for (index, value) in row.iter().enumerate() {
            if index != 0 {
                output.push(',');
            }
            append_csv_field(&mut output, value);
        }
        output.push('\n');
    }
    output
}

fn append_csv_field(output: &mut String, value: &str) {
    if value.contains(',') || value.contains('"') || value.contains('\r') || value.contains('\n') {
        output.push('"');
        for character in value.chars() {
            if character == '"' {
                output.push('"');
            }
            output.push(character);
        }
        output.push('"');
    } else {
        output.push_str(value);
    }
}

#[cfg(test)]
mod tests {
    use super::{render_csv, render_jsonl};
    use crate::LogStore;

    #[test]
    fn jsonl_serializes_full_entries_in_input_order() {
        let mut store = LogStore::new();
        store.append_line("service.log", 1, r#"{"level":"INFO","message":"ready"}"#);
        store.append_line("service.log", 2, "ERROR startup failed");
        let entries = [&store.entries[1], &store.entries[0]];

        let output = render_jsonl(&entries).unwrap();
        let lines = output.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 2);
        let first: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
        let second: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(first["id"], 1);
        assert_eq!(first["raw"], "ERROR startup failed");
        assert_eq!(second["id"], 0);
        assert_eq!(second["fields"]["message"], "ready");
    }

    #[test]
    fn csv_has_header_when_empty() {
        assert_eq!(
            render_csv(&[]),
            "id,source,line_number,timestamp,level,message,raw,fields\n"
        );
    }

    #[test]
    fn csv_escapes_delimiters_quotes_and_line_breaks() {
        let mut store = LogStore::new();
        store.append_line(
            "service,primary.log",
            3,
            "INFO first line\nsecond, \"quoted\"",
        );
        let output = render_csv(&[&store.entries[0]]);

        assert!(output.starts_with("id,source,line_number,timestamp,level,message,raw,fields\n"));
        assert!(output.contains("0,\"service,primary.log\",3,,INFO,"));
        assert!(output.contains("\"INFO first line\nsecond, \"\"quoted\"\"\""));
        assert!(output.ends_with("\"{\"\"level\"\":\"\"INFO\"\"}\"\n"));
    }
}
