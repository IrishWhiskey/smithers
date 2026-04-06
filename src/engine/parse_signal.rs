use crate::config::OutputFormat;
use crate::error::InvalidSignal;
use serde_json::Value;

/// Extracts a declared output signal from raw backend output.
///
/// The extraction strategy depends on the output format:
///
/// - **ACP** (stream-json): Parses each JSON line, extracts text from `assistant`
///   message content blocks, and scans the concatenated text for signals using
///   last-match. Non-JSON lines are treated as plain text (for mixed output).
/// - **JSON**: Attempts to parse the output as a single JSON object and extract
///   a top-level `signal` field. Falls back to text scanning if parsing fails.
/// - **TEXT**: Scans lines in reverse (last match wins), trims whitespace, and
///   checks for an exact match against any signal in `valid_signals`.
pub fn parse_signal(
    output: &str,
    valid_signals: &[&str],
    format: OutputFormat,
) -> Result<String, InvalidSignal> {
    match format {
        OutputFormat::Acp => parse_signal_acp(output, valid_signals),
        OutputFormat::Json => parse_signal_json(output, valid_signals),
        OutputFormat::Text => parse_signal_text(output, valid_signals),
    }
}

/// ACP format: each line is a JSON object. Extract text from assistant messages
/// and scan for signals. Non-JSON lines are passed through as-is for mixed output.
fn parse_signal_acp(output: &str, valid_signals: &[&str]) -> Result<String, InvalidSignal> {
    let mut text_buffer = String::new();

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
            // Try to extract text from assistant message content blocks.
            if let Some(content) = value
                .get("type")
                .and_then(|t| t.as_str())
                .and_then(|t| if t == "assistant" { Some(t) } else { None })
                .and_then(|_| {
                    value
                        .get("message")
                        .and_then(|m| m.get("content"))
                        .and_then(|c| c.as_array())
                })
            {
                for block in content {
                    if block.get("type").and_then(|t| t.as_str()) == Some("text") {
                        if let Some(text) = block.get("text").and_then(|t| t.as_str()) {
                            text_buffer.push_str(text);
                            text_buffer.push('\n');
                        }
                    }
                }
            }
            // Non-assistant JSON lines (system, tool_result, result, etc.) are skipped.
        } else {
            // Non-JSON line — treat as plain text (handles mixed output).
            text_buffer.push_str(trimmed);
            text_buffer.push('\n');
        }
    }

    parse_signal_text(&text_buffer, valid_signals)
}

/// JSON format: try to extract a top-level `signal` field. Fall back to text
/// scanning if the output is not valid JSON.
fn parse_signal_json(output: &str, valid_signals: &[&str]) -> Result<String, InvalidSignal> {
    if let Ok(value) = serde_json::from_str::<Value>(output) {
        if let Some(signal) = value.get("signal").and_then(|s| s.as_str()) {
            if valid_signals.contains(&signal) {
                return Ok(signal.to_string());
            }
        }
    }

    // Fall back to text scanning for non-JSON or missing signal field.
    parse_signal_text(output, valid_signals)
}

/// TEXT format: scan lines in reverse (last match wins).
fn parse_signal_text(output: &str, valid_signals: &[&str]) -> Result<String, InvalidSignal> {
    for line in output.lines().rev() {
        let trimmed = line.trim();
        for &signal in valid_signals {
            if trimmed == signal {
                return Ok(signal.to_string());
            }
        }
    }

    Err(InvalidSignal {
        valid: valid_signals.iter().map(|s| s.to_string()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── TEXT format tests (original behavior) ──────────────────────────

    #[test]
    fn text_signal_on_last_line() {
        let output = "Some reasoning text\nPASS";
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL"], OutputFormat::Text).unwrap(),
            "PASS"
        );
    }

    #[test]
    fn text_signal_in_middle_with_text_after() {
        let output = "PASS\nSome trailing text";
        // "Some trailing text" is not a valid signal, but PASS is found scanning from bottom
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL"], OutputFormat::Text).unwrap(),
            "PASS"
        );
    }

    #[test]
    fn text_multiple_signals_last_one_wins() {
        let output = "PASS\nsome text\nFAIL";
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL"], OutputFormat::Text).unwrap(),
            "FAIL"
        );
    }

    #[test]
    fn text_signal_in_prose_then_different_signal_last() {
        let output = "I considered PASS but there are issues\nFAIL";
        // "I considered PASS but..." is not an exact line match
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL"], OutputFormat::Text).unwrap(),
            "FAIL"
        );
    }

    #[test]
    fn text_no_signal_in_output() {
        let output = "Just some text\nNothing relevant here";
        let err = parse_signal(output, &["PASS", "FAIL"], OutputFormat::Text).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn text_empty_output() {
        let err = parse_signal("", &["PASS", "FAIL"], OutputFormat::Text).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn text_signal_with_leading_trailing_whitespace() {
        let output = "Some text\n  PASS  \n";
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL"], OutputFormat::Text).unwrap(),
            "PASS"
        );
    }

    #[test]
    fn text_signal_as_substring_not_matched() {
        let output = "PASSING\nFAILURE";
        let err = parse_signal(output, &["PASS", "FAIL"], OutputFormat::Text).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn text_case_sensitivity() {
        let output = "pass\nfail";
        let err = parse_signal(output, &["PASS", "FAIL"], OutputFormat::Text).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn text_multiple_valid_signals_correct_one_returned() {
        let output = "Reviewing code...\nLOOP_COMPLETE";
        assert_eq!(
            parse_signal(
                output,
                &["PASS", "FAIL", "LOOP_COMPLETE"],
                OutputFormat::Text
            )
            .unwrap(),
            "LOOP_COMPLETE"
        );
    }

    // ── ACP format tests ──────────────────────────────────────────────

    #[test]
    fn acp_signal_in_assistant_text_block() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Review done.\nNEEDS_FIXES"}]}}"#;
        let output = format!("{line}\n");
        assert_eq!(
            parse_signal(&output, &["APPROVED", "NEEDS_FIXES"], OutputFormat::Acp).unwrap(),
            "NEEDS_FIXES"
        );
    }

    #[test]
    fn acp_signal_on_own_line_in_text_block() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"All good.\nPASS"}]}}"#;
        let output = format!("{line}\n");
        assert_eq!(
            parse_signal(&output, &["PASS", "FAIL"], OutputFormat::Acp).unwrap(),
            "PASS"
        );
    }

    #[test]
    fn acp_last_assistant_message_wins() {
        let line1 = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"PASS"}]}}"#;
        let line2 = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"FAIL"}]}}"#;
        let output = format!("{line1}\n{line2}\n");
        assert_eq!(
            parse_signal(&output, &["PASS", "FAIL"], OutputFormat::Acp).unwrap(),
            "FAIL"
        );
    }

    #[test]
    fn acp_skips_non_assistant_lines() {
        let system = r#"{"type":"system","subtype":"init","session_id":"abc"}"#;
        let assistant =
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"DONE"}]}}"#;
        let result =
            r#"{"type":"result","total_cost_usd":1.59,"duration_ms":205700,"num_turns":54}"#;
        let output = format!("{system}\n{assistant}\n{result}\n");
        assert_eq!(
            parse_signal(&output, &["DONE", "RETRY"], OutputFormat::Acp).unwrap(),
            "DONE"
        );
    }

    #[test]
    fn acp_no_signal_returns_error() {
        let line = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"No signal here"}]}}"#;
        let output = format!("{line}\n");
        let err = parse_signal(&output, &["PASS", "FAIL"], OutputFormat::Acp).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn acp_mixed_json_and_plain_text() {
        let json_line =
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Reasoning"}]}}"#;
        let output = format!("{json_line}\nAPPROVED\n");
        assert_eq!(
            parse_signal(&output, &["APPROVED", "NEEDS_FIXES"], OutputFormat::Acp).unwrap(),
            "APPROVED"
        );
    }

    #[test]
    fn acp_empty_output() {
        let err = parse_signal("", &["PASS", "FAIL"], OutputFormat::Acp).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn acp_tool_use_blocks_skipped() {
        let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","id":"1","input":{"command":"ls"}}]}}"#;
        let text = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"LOOP_COMPLETE"}]}}"#;
        let output = format!("{tool}\n{text}\n");
        assert_eq!(
            parse_signal(&output, &["LOOP_COMPLETE", "RETRY"], OutputFormat::Acp).unwrap(),
            "LOOP_COMPLETE"
        );
    }

    // ── JSON format tests ──────────────────────────────────────────────

    #[test]
    fn json_signal_field_extracted() {
        let output = r#"{"signal":"PASS","text":"All good"}"#;
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL"], OutputFormat::Json).unwrap(),
            "PASS"
        );
    }

    #[test]
    fn json_invalid_signal_rejected() {
        let output = r#"{"signal":"UNKNOWN","text":"Hmm"}"#;
        let err = parse_signal(output, &["PASS", "FAIL"], OutputFormat::Json).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn json_no_signal_field_falls_back_to_text() {
        let output = "No JSON here\nPASS";
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL"], OutputFormat::Json).unwrap(),
            "PASS"
        );
    }

    #[test]
    fn json_invalid_json_falls_back_to_text() {
        let output = "Not JSON at all\nFAIL";
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL"], OutputFormat::Json).unwrap(),
            "FAIL"
        );
    }
}
