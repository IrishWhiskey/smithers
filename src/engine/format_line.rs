use serde_json::Value;

/// Formats an ACP stream-json line for human-readable terminal display.
///
/// Returns `Some(formatted)` if the line should be displayed, or `None` to skip it.
/// Non-JSON lines are passed through unchanged. JSON lines are parsed and only
/// human-readable content is extracted (assistant text, tool names, result summaries).
/// The raw line is always preserved in the caller's buffer for signal parsing.
pub fn format_acp_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let value: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(_) => return Some(line.to_string()),
    };

    let msg_type = value.get("type")?.as_str()?;

    match msg_type {
        "assistant" => format_assistant(&value),
        "result" => format_result(&value),
        _ => None,
    }
}

/// Extracts displayable content from an assistant message.
///
/// Iterates `message.content[]` and formats each block:
/// - `text` → the text content followed by a newline
/// - `tool_use` → `"> {tool_name}\n"`
/// - `thinking` and others → skipped
fn format_assistant(value: &Value) -> Option<String> {
    let content = value.get("message")?.get("content")?.as_array()?;
    let mut output = String::new();

    for block in content {
        let block_type = match block.get("type").and_then(|t| t.as_str()) {
            Some(t) => t,
            None => continue,
        };

        match block_type {
            "text" => {
                if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                    output.push_str(text);
                    output.push('\n');
                }
            }
            "tool_use" => {
                if let Some(name) = block.get("name").and_then(|n| n.as_str()) {
                    let subject = extract_tool_subject(block);
                    match subject {
                        Some(s) => output.push_str(&format!("> {name} {s}\n")),
                        None => output.push_str(&format!("> {name}\n")),
                    }
                }
            }
            _ => {}
        }
    }

    if output.is_empty() {
        None
    } else {
        Some(output)
    }
}

/// Extracts a human-readable subject from a tool_use input object.
///
/// Checks common input field names (`file_path`, `command`, `pattern`, `path`)
/// and returns the first match. For multi-line values (e.g. long bash commands),
/// only the first line is returned.
fn extract_tool_subject(block: &Value) -> Option<String> {
    let input = block.get("input")?;
    for key in &["file_path", "command", "pattern", "path"] {
        if let Some(val) = input.get(key).and_then(|v| v.as_str()) {
            let first_line = val.lines().next().unwrap_or(val);
            return Some(first_line.to_string());
        }
    }
    None
}

/// Extracts a summary line from a result message.
///
/// Displays cost, duration, and turn count when available.
fn format_result(value: &Value) -> Option<String> {
    let mut parts = Vec::new();

    if let Some(cost) = value.get("total_cost_usd").and_then(|c| c.as_f64()) {
        parts.push(format!("${cost:.2}"));
    }
    if let Some(duration) = value.get("duration_ms").and_then(|d| d.as_u64()) {
        let secs = duration as f64 / 1000.0;
        parts.push(format!("{secs:.1}s"));
    }
    if let Some(turns) = value.get("num_turns").and_then(|n| n.as_u64()) {
        parts.push(format!("{turns} turns"));
    }

    if parts.is_empty() {
        None
    } else {
        Some(format!("[{}]\n", parts.join(" | ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_content_displayed() {
        let line =
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello world"}]}}"#;
        assert_eq!(format_acp_line(line), Some("Hello world\n".to_string()));
    }

    #[test]
    fn tool_use_shows_name_with_file_path() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","id":"123","input":{"file_path":"src/main.rs"}}]}}"#;
        assert_eq!(
            format_acp_line(line),
            Some("> Read src/main.rs\n".to_string())
        );
    }

    #[test]
    fn tool_use_shows_name_with_command() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","id":"123","input":{"command":"cargo test"}}]}}"#;
        assert_eq!(
            format_acp_line(line),
            Some("> Bash cargo test\n".to_string())
        );
    }

    #[test]
    fn tool_use_multiline_command_shows_first_line() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","id":"123","input":{"command":"echo hello\necho world"}}]}}"#;
        assert_eq!(
            format_acp_line(line),
            Some("> Bash echo hello\n".to_string())
        );
    }

    #[test]
    fn tool_use_empty_input_shows_name_only() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","id":"123","input":{}}]}}"#;
        assert_eq!(format_acp_line(line), Some("> Read\n".to_string()));
    }

    #[test]
    fn thinking_block_skipped() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"Let me think...","signature":"abc"}]}}"#;
        assert_eq!(format_acp_line(line), None);
    }

    #[test]
    fn result_shows_summary() {
        let line = r#"{"type":"result","total_cost_usd":0.15,"duration_ms":18380,"num_turns":7}"#;
        assert_eq!(
            format_acp_line(line),
            Some("[$0.15 | 18.4s | 7 turns]\n".to_string())
        );
    }

    #[test]
    fn result_partial_fields() {
        let line = r#"{"type":"result","duration_ms":5000}"#;
        assert_eq!(format_acp_line(line), Some("[5.0s]\n".to_string()));
    }

    #[test]
    fn tool_result_skipped() {
        let line = r#"{"type":"tool_result","tool_use_id":"123","content":"lots of output"}"#;
        assert_eq!(format_acp_line(line), None);
    }

    #[test]
    fn user_message_skipped() {
        let line = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"interrupted"}]}}"#;
        assert_eq!(format_acp_line(line), None);
    }

    #[test]
    fn system_message_skipped() {
        let line = r#"{"type":"system","subtype":"init","session_id":"abc"}"#;
        assert_eq!(format_acp_line(line), None);
    }

    #[test]
    fn non_json_passed_through() {
        let line = "PASS\n";
        assert_eq!(format_acp_line(line), Some("PASS\n".to_string()));
    }

    #[test]
    fn empty_line_skipped() {
        assert_eq!(format_acp_line(""), None);
        assert_eq!(format_acp_line("  \n"), None);
    }

    #[test]
    fn json_without_type_skipped() {
        let line = r#"{"foo":"bar"}"#;
        assert_eq!(format_acp_line(line), None);
    }

    #[test]
    fn multiple_content_blocks() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello"},{"type":"tool_use","name":"Bash","id":"1","input":{"command":"ls"}}]}}"#;
        assert_eq!(
            format_acp_line(line),
            Some("Hello\n> Bash ls\n".to_string())
        );
    }
}
