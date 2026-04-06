use crate::agent::Agent;

/// Assembles the full prompt sent to a backend for an agent step.
///
/// The prompt is built in this order:
/// 1. Context preamble (agent name, step name, incoming signal — machine-generated framing)
/// 2. Agent prompt body (system prompt — defines agent role and behavior)
/// 3. Task prompt (the user's --prompt — defines what needs to be done)
/// 4. Previous step output (if present and non-empty), truncated to `max_output_bytes`
/// 5. Output signal definitions (always)
/// 6. Retry context (if present)
///
/// `max_output_bytes` controls how many bytes of the previous step's output are
/// included. Output exceeding this limit is truncated with a marker. Pass `0` to
/// disable truncation (include the full output).
pub fn assemble_prompt(
    agent: &Agent,
    task_prompt: &str,
    last_output: Option<&str>,
    retry_context: Option<&str>,
    context: &PromptContext<'_>,
    max_output_bytes: usize,
) -> String {
    // Context preamble — machine-generated framing so the agent knows who it
    // is and why it was activated. Placed first so the agent reads its purpose
    // before its own instructions.
    let mut prompt = format!(
        "You are the **{}** agent, activated on step **{}**.",
        agent.name, context.step_name,
    );
    if let Some(signal) = context.incoming_signal {
        prompt.push_str(&format!(
            "\nThe previous step emitted signal **{}** to activate you.",
            signal,
        ));
    }

    // Agent prompt body — the agent's own instructions.
    prompt.push_str("\n\n");
    prompt.push_str(&agent.prompt_body);

    // Task prompt — the user's actual request.
    prompt.push_str("\n\n## Task\n\n");
    prompt.push_str(task_prompt);

    // Previous step output — only if Some and non-empty.
    // Truncated to max_output_bytes (0 = no limit).
    if let Some(output) = last_output {
        if !output.is_empty() {
            prompt.push_str("\n\n## Previous Step Output\n\n");
            if max_output_bytes > 0 && output.len() > max_output_bytes {
                // Find a char boundary to avoid panicking on multi-byte chars.
                let truncate_at = find_char_boundary(output, max_output_bytes);
                prompt.push_str(&output[..truncate_at]);
                prompt.push_str("\n\n[... output truncated ...]");
            } else {
                prompt.push_str(output);
            }
        }
    }

    // Output signal definitions — always appended.
    prompt.push_str("\n\n## Output Signals\n\n");
    prompt.push_str(
        "You MUST end your response with exactly one of the following signals on its own line:\n",
    );
    for (name, description) in &agent.outputs {
        prompt.push_str(&format!("\n- {name}: {description}"));
    }

    // Retry context — only if present.
    if let Some(context) = retry_context {
        prompt.push_str("\n\n## Retry Required\n\n");
        prompt.push_str(context);
        prompt.push_str(
            "\nYou MUST end your response with exactly one of the following signals on its own line:\n",
        );
        for name in agent.outputs.keys() {
            prompt.push_str(&format!("\n- {name}"));
        }
        prompt.push_str("\n\nDo not include any text after the signal line.");
    }

    prompt
}

/// Find the largest index `<= limit` that falls on a valid UTF-8 char boundary.
///
/// This avoids panicking when truncating a string at an arbitrary byte offset
/// that might land in the middle of a multi-byte character.
fn find_char_boundary(s: &str, limit: usize) -> usize {
    if limit >= s.len() {
        return s.len();
    }
    let mut i = limit;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Machine-generated context for an agent step invocation.
///
/// Provides structural framing so the agent knows its identity within the
/// workflow and why it was activated, independent of the agent's own prompt body.
pub struct PromptContext<'a> {
    /// The workflow step name (e.g., "developer", "reviewer").
    pub step_name: &'a str,
    /// The signal from the previous step that triggered the transition to this step
    /// (e.g., "NEEDS_FIXES"). `None` for the workflow entry step.
    pub incoming_signal: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;

    fn make_agent(outputs: Vec<(&str, &str)>) -> Agent {
        let mut map = IndexMap::new();
        for (k, v) in outputs {
            map.insert(k.to_string(), v.to_string());
        }
        Agent {
            name: "test-agent".to_string(),
            description: "A test agent".to_string(),
            outputs: map,
            prompt_body: "You are a code reviewer.".to_string(),
        }
    }

    fn default_context<'a>() -> PromptContext<'a> {
        PromptContext {
            step_name: "test-step",
            incoming_signal: None,
        }
    }

    /// Default max_output_bytes for tests — large enough that no test output
    /// gets truncated unless the test explicitly sets a small value.
    const DEFAULT_MAX_OUTPUT: usize = 1024 * 1024;

    #[test]
    fn no_previous_output_no_retry() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let ctx = default_context();
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            None,
            None,
            &ctx,
            DEFAULT_MAX_OUTPUT,
        );

        assert!(result
            .starts_with("You are the **test-agent** agent, activated on step **test-step**."));
        assert!(result.contains("You are a code reviewer."));
        assert!(result.contains("## Task"));
        assert!(result.contains("Fix the login bug"));
        assert!(!result.contains("## Previous Step Output"));
        assert!(result.contains("## Output Signals"));
        assert!(!result.contains("## Retry Required"));
        assert!(result.contains("- PASS: Code is good"));
        assert!(result.contains("- FAIL: Changes needed"));
    }

    #[test]
    fn with_previous_output() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = default_context();
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            Some("All tests passed"),
            None,
            &ctx,
            DEFAULT_MAX_OUTPUT,
        );

        assert!(result.contains("## Previous Step Output"));
        assert!(result.contains("All tests passed"));
    }

    #[test]
    fn empty_previous_output_omitted() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = default_context();
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            Some(""),
            None,
            &ctx,
            DEFAULT_MAX_OUTPUT,
        );

        assert!(!result.contains("## Previous Step Output"));
    }

    #[test]
    fn with_retry_context() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let ctx = default_context();
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            None,
            Some("Your previous response did not contain a valid output signal."),
            &ctx,
            DEFAULT_MAX_OUTPUT,
        );

        assert!(result.contains("## Retry Required"));
        assert!(result.contains("Your previous response did not contain a valid output signal."));
        assert!(result.contains("Do not include any text after the signal line."));
        // Retry section lists signal names without descriptions.
        let retry_section = result.split("## Retry Required").nth(1).unwrap();
        assert!(retry_section.contains("- PASS\n"));
        assert!(retry_section.contains("- FAIL\n"));
    }

    #[test]
    fn signal_order_matches_indexmap() {
        let agent = make_agent(vec![
            ("ALPHA", "First"),
            ("BETA", "Second"),
            ("GAMMA", "Third"),
        ]);
        let ctx = default_context();
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            None,
            None,
            &ctx,
            DEFAULT_MAX_OUTPUT,
        );

        let alpha_pos = result.find("- ALPHA:").unwrap();
        let beta_pos = result.find("- BETA:").unwrap();
        let gamma_pos = result.find("- GAMMA:").unwrap();
        assert!(alpha_pos < beta_pos);
        assert!(beta_pos < gamma_pos);
    }

    #[test]
    fn all_sections_correct_order() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let ctx = default_context();
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            Some("previous output here"),
            Some("Your previous response did not contain a valid output signal."),
            &ctx,
            DEFAULT_MAX_OUTPUT,
        );

        let preamble_pos = result.find("You are the **test-agent** agent").unwrap();
        let body_pos = result.find("You are a code reviewer.").unwrap();
        let task_pos = result.find("## Task").unwrap();
        let prev_pos = result.find("## Previous Step Output").unwrap();
        let signals_pos = result.find("## Output Signals").unwrap();
        let retry_pos = result.find("## Retry Required").unwrap();

        assert!(preamble_pos < body_pos);
        assert!(body_pos < task_pos);
        assert!(task_pos < prev_pos);
        assert!(prev_pos < signals_pos);
        assert!(signals_pos < retry_pos);
    }

    #[test]
    fn preamble_without_incoming_signal() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = PromptContext {
            step_name: "reviewer",
            incoming_signal: None,
        };
        let result = assemble_prompt(
            &agent,
            "Review the code",
            None,
            None,
            &ctx,
            DEFAULT_MAX_OUTPUT,
        );

        assert!(
            result.starts_with("You are the **test-agent** agent, activated on step **reviewer**.")
        );
        assert!(!result.contains("The previous step emitted signal"));
    }

    #[test]
    fn preamble_with_incoming_signal() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = PromptContext {
            step_name: "developer",
            incoming_signal: Some("NEEDS_FIXES"),
        };
        let result = assemble_prompt(
            &agent,
            "Fix the issues",
            None,
            None,
            &ctx,
            DEFAULT_MAX_OUTPUT,
        );

        assert!(result
            .starts_with("You are the **test-agent** agent, activated on step **developer**."));
        assert!(
            result.contains("The previous step emitted signal **NEEDS_FIXES** to activate you.")
        );
    }

    // ── Truncation tests ──────────────────────────────────────────────

    #[test]
    fn output_truncated_when_exceeds_limit() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = default_context();
        // Use a distinctive pattern so we can verify the tail is missing.
        let long_output: String = (0..200).map(|i| format!("line{i}\n")).collect();
        let result = assemble_prompt(
            &agent,
            "Fix the bug",
            Some(&long_output),
            None,
            &ctx,
            100, // max_output_bytes = 100, output is much larger
        );

        assert!(result.contains("## Previous Step Output"));
        assert!(result.contains("[... output truncated ...]"));
        // The truncated portion should contain at most 100 bytes of the output.
        let prev_section = result.split("## Previous Step Output").nth(1).unwrap();
        let truncation_pos = prev_section.find("[... output truncated ...]").unwrap();
        let output_text = &prev_section[..truncation_pos];
        // Trim the leading whitespace/newlines to measure just the output content.
        let trimmed = output_text.trim();
        assert!(
            trimmed.len() <= 100,
            "truncated output should be <= 100 bytes, got {}",
            trimmed.len()
        );
        // Verify that later lines (which would be beyond the 100-byte limit) are absent.
        assert!(
            !result.contains("line100\n"),
            "content well beyond the limit should not appear"
        );
    }

    #[test]
    fn output_not_truncated_when_within_limit() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = default_context();
        let short_output = "All tests passed";
        let result = assemble_prompt(
            &agent,
            "Fix the bug",
            Some(short_output),
            None,
            &ctx,
            1024, // max_output_bytes larger than output
        );

        assert!(result.contains("## Previous Step Output"));
        assert!(result.contains(short_output));
        assert!(!result.contains("[... output truncated ...]"));
    }

    #[test]
    fn output_not_truncated_when_limit_is_zero() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = default_context();
        let long_output = "x".repeat(10_000);
        let result = assemble_prompt(
            &agent,
            "Fix the bug",
            Some(&long_output),
            None,
            &ctx,
            0, // max_output_bytes = 0 means no truncation
        );

        assert!(result.contains("## Previous Step Output"));
        assert!(result.contains(&long_output));
        assert!(!result.contains("[... output truncated ...]"));
    }

    #[test]
    fn truncation_respects_multibyte_char_boundaries() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = default_context();
        // Each emoji is 4 bytes in UTF-8.
        let output = "😀".repeat(50); // 200 bytes total
        let result = assemble_prompt(
            &agent,
            "Fix the bug",
            Some(&output),
            None,
            &ctx,
            50, // 50 bytes — would land in the middle of a 4-byte char
        );

        assert!(result.contains("## Previous Step Output"));
        assert!(result.contains("[... output truncated ...]"));
        // The prompt string must be valid UTF-8 (no panic during construction).
        let prev_section = result.split("## Previous Step Output").nth(1).unwrap();
        let truncation_pos = prev_section.find("[... output truncated ...]").unwrap();
        let output_text = &prev_section[..truncation_pos];
        // Verify the truncated text is valid UTF-8 by re-encoding it.
        assert!(output_text
            .trim()
            .is_char_boundary(output_text.trim().len()));
    }

    #[test]
    fn find_char_boundary_returns_len_when_limit_exceeds() {
        let s = "hello";
        assert_eq!(find_char_boundary(s, 100), 5);
    }

    #[test]
    fn find_char_boundary_returns_limit_on_ascii() {
        let s = "hello world";
        assert_eq!(find_char_boundary(s, 5), 5);
    }

    #[test]
    fn find_char_boundary_backs_up_on_multibyte() {
        // "😀" is 4 bytes: [0xF0, 0x9F, 0x98, 0x80]
        let s = "😀😀"; // 8 bytes
                        // Byte index 5 is in the middle of the second emoji.
                        // Should back up to 4 (start of second emoji).
        assert_eq!(find_char_boundary(s, 5), 4);
    }
}
