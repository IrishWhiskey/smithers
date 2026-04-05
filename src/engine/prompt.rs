use crate::agent::Agent;

/// Assembles the full prompt sent to a backend for an agent step.
///
/// The prompt is built in this order:
/// 1. Agent prompt body (system prompt — defines agent role and behavior)
/// 2. Task prompt (the user's --prompt — defines what needs to be done)
/// 3. Previous step output (if present and non-empty)
/// 4. Output signal definitions (always)
/// 5. Retry context (if present)
pub fn assemble_prompt(
    agent: &Agent,
    task_prompt: &str,
    last_output: Option<&str>,
    retry_context: Option<&str>,
) -> String {
    let mut prompt = agent.prompt_body.clone();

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

    #[test]
    fn no_previous_output_no_retry() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let result = assemble_prompt(&agent, "Fix the login bug", None, None);

        assert!(result.starts_with("You are a code reviewer."));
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
        let result = assemble_prompt(&agent, "Fix the login bug", Some("All tests passed"), None);

        assert!(result.contains("## Previous Step Output"));
        assert!(result.contains("All tests passed"));
    }

    #[test]
    fn empty_previous_output_omitted() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let result = assemble_prompt(&agent, "Fix the login bug", Some(""), None);

        assert!(!result.contains("## Previous Step Output"));
    }

    #[test]
    fn with_retry_context() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            None,
            Some("Your previous response did not contain a valid output signal."),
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
        let result = assemble_prompt(&agent, "Fix the login bug", None, None);

        let alpha_pos = result.find("- ALPHA:").unwrap();
        let beta_pos = result.find("- BETA:").unwrap();
        let gamma_pos = result.find("- GAMMA:").unwrap();
        assert!(alpha_pos < beta_pos);
        assert!(beta_pos < gamma_pos);
    }

    #[test]
    fn all_sections_correct_order() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            Some("previous output here"),
            Some("Your previous response did not contain a valid output signal."),
        );

        let body_pos = result.find("You are a code reviewer.").unwrap();
        let task_pos = result.find("## Task").unwrap();
        let prev_pos = result.find("## Previous Step Output").unwrap();
        let signals_pos = result.find("## Output Signals").unwrap();
        let retry_pos = result.find("## Retry Required").unwrap();

        assert!(body_pos < task_pos);
        assert!(task_pos < prev_pos);
        assert!(prev_pos < signals_pos);
        assert!(signals_pos < retry_pos);
    }
}
