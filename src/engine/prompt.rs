use crate::agent::Agent;

/// Assembles the full prompt sent to a backend for an agent step.
///
/// The prompt is built in this order:
/// 1. Context preamble (agent name, step name, incoming signal — machine-generated framing)
/// 2. Agent prompt body (system prompt — defines agent role and behavior)
/// 3. Task prompt (the user's --prompt — defines what needs to be done)
/// 4. Previous step output (if present and non-empty)
/// 5. Output signal definitions (always)
/// 6. Retry context (if present)
pub fn assemble_prompt(
    agent: &Agent,
    task_prompt: &str,
    last_output: Option<&str>,
    retry_context: Option<&str>,
    context: &PromptContext<'_>,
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
    if let Some(output) = last_output {
        if !output.is_empty() {
            prompt.push_str("\n\n## Previous Step Output\n\n");
            prompt.push_str(output);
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

    #[test]
    fn no_previous_output_no_retry() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let ctx = default_context();
        let result = assemble_prompt(&agent, "Fix the login bug", None, None, &ctx);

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
        );

        assert!(result.contains("## Previous Step Output"));
        assert!(result.contains("All tests passed"));
    }

    #[test]
    fn empty_previous_output_omitted() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let ctx = default_context();
        let result = assemble_prompt(&agent, "Fix the login bug", Some(""), None, &ctx);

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
        let result = assemble_prompt(&agent, "Fix the login bug", None, None, &ctx);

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
        let result = assemble_prompt(&agent, "Review the code", None, None, &ctx);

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
        let result = assemble_prompt(&agent, "Fix the issues", None, None, &ctx);

        assert!(result
            .starts_with("You are the **test-agent** agent, activated on step **developer**."));
        assert!(
            result.contains("The previous step emitted signal **NEEDS_FIXES** to activate you.")
        );
    }
}
