use std::path::Path;

use super::caveman::{preamble_for, CavemanLevel};
use crate::agent::Agent;

/// Assembles the full prompt sent to a backend for an agent step.
///
/// The prompt is built in this order:
/// 1. Context preamble (agent name, step name, incoming signal — machine-generated framing)
/// 2. Agent prompt body (system prompt — defines agent role and behavior)
/// 3. Task prompt (the user's --prompt — defines what needs to be done)
/// 4. Handoff section (feature directory path + read/write instructions)
/// 5. Response Style (caveman preamble, if set)
/// 6. Output signal definitions (always)
/// 7. Retry context (if present)
pub fn assemble_prompt(
    agent: &Agent,
    task_prompt: &str,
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

    // Handoff section — tells the agent where to read/write handoff context.
    let feature_dir = context.feature_dir.display();
    prompt.push_str("\n\n## Handoff\n\n");
    prompt.push_str(&format!(
        "Your feature directory is `{feature_dir}`.\n\n\
         - **Before starting**: If `{feature_dir}/handoff.md` exists, read it for context from the prior step.\n\
         - **Before signaling**: Write a 3-5 sentence summary of what you did and any important context \
         for the next step to `{feature_dir}/handoff.md` (overwrite any existing content).",
    ));

    // Response Style — caveman preamble (if set). Placed right before the
    // signal list so LLM recency weighting maximises adherence while the
    // signal guard inside the preamble reinforces the following Output
    // Signals section.
    if let Some(level) = context.caveman {
        prompt.push_str("\n\n## Response Style\n\n");
        prompt.push_str(&preamble_for(level));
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
    /// The feature directory path (e.g., `.smithers/features/add-auth/`).
    pub feature_dir: &'a Path,
    /// Optional caveman response-style level. When `Some`, a `## Response
    /// Style` section is injected immediately before `## Output Signals`.
    pub caveman: Option<CavemanLevel>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use indexmap::IndexMap;
    use std::path::PathBuf;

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

    fn default_feature_dir() -> PathBuf {
        PathBuf::from(".smithers/features/test-feat")
    }

    fn default_context(feature_dir: &Path) -> PromptContext<'_> {
        PromptContext {
            step_name: "test-step",
            incoming_signal: None,
            feature_dir,
            caveman: None,
        }
    }

    #[test]
    fn basic_prompt_no_retry() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let fd = default_feature_dir();
        let ctx = default_context(&fd);
        let result = assemble_prompt(&agent, "Fix the login bug", None, &ctx);

        assert!(result
            .starts_with("You are the **test-agent** agent, activated on step **test-step**."));
        assert!(result.contains("You are a code reviewer."));
        assert!(result.contains("## Task"));
        assert!(result.contains("Fix the login bug"));
        assert!(result.contains("## Handoff"));
        assert!(!result.contains("## Previous Step Output"));
        assert!(result.contains("## Output Signals"));
        assert!(!result.contains("## Retry Required"));
        assert!(result.contains("- PASS: Code is good"));
        assert!(result.contains("- FAIL: Changes needed"));
    }

    #[test]
    fn handoff_section_includes_feature_dir() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let fd = PathBuf::from(".smithers/features/add-auth");
        let ctx = default_context(&fd);
        let result = assemble_prompt(&agent, "Add auth", None, &ctx);

        assert!(result.contains("## Handoff"));
        assert!(result.contains(".smithers/features/add-auth"));
        assert!(result.contains("handoff.md"));
    }

    #[test]
    fn with_retry_context() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let fd = default_feature_dir();
        let ctx = default_context(&fd);
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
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
        let fd = default_feature_dir();
        let ctx = default_context(&fd);
        let result = assemble_prompt(&agent, "Fix the login bug", None, &ctx);

        let alpha_pos = result.find("- ALPHA:").unwrap();
        let beta_pos = result.find("- BETA:").unwrap();
        let gamma_pos = result.find("- GAMMA:").unwrap();
        assert!(alpha_pos < beta_pos);
        assert!(beta_pos < gamma_pos);
    }

    #[test]
    fn all_sections_correct_order() {
        let agent = make_agent(vec![("PASS", "Code is good"), ("FAIL", "Changes needed")]);
        let fd = default_feature_dir();
        let ctx = default_context(&fd);
        let result = assemble_prompt(
            &agent,
            "Fix the login bug",
            Some("Your previous response did not contain a valid output signal."),
            &ctx,
        );

        let preamble_pos = result.find("You are the **test-agent** agent").unwrap();
        let body_pos = result.find("You are a code reviewer.").unwrap();
        let task_pos = result.find("## Task").unwrap();
        let handoff_pos = result.find("## Handoff").unwrap();
        let signals_pos = result.find("## Output Signals").unwrap();
        let retry_pos = result.find("## Retry Required").unwrap();

        assert!(preamble_pos < body_pos);
        assert!(body_pos < task_pos);
        assert!(task_pos < handoff_pos);
        assert!(handoff_pos < signals_pos);
        assert!(signals_pos < retry_pos);
    }

    #[test]
    fn preamble_without_incoming_signal() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let fd = default_feature_dir();
        let ctx = PromptContext {
            step_name: "reviewer",
            incoming_signal: None,
            feature_dir: &fd,
            caveman: None,
        };
        let result = assemble_prompt(&agent, "Review the code", None, &ctx);

        assert!(
            result.starts_with("You are the **test-agent** agent, activated on step **reviewer**.")
        );
        assert!(!result.contains("The previous step emitted signal"));
    }

    #[test]
    fn preamble_with_incoming_signal() {
        let agent = make_agent(vec![("DONE", "Task complete")]);
        let fd = default_feature_dir();
        let ctx = PromptContext {
            step_name: "developer",
            incoming_signal: Some("NEEDS_FIXES"),
            feature_dir: &fd,
            caveman: None,
        };
        let result = assemble_prompt(&agent, "Fix the issues", None, &ctx);

        assert!(result
            .starts_with("You are the **test-agent** agent, activated on step **developer**."));
        assert!(
            result.contains("The previous step emitted signal **NEEDS_FIXES** to activate you.")
        );
    }

    #[test]
    fn caveman_none_omits_response_style_section() {
        let agent = make_agent(vec![("PASS", "ok")]);
        let fd = default_feature_dir();
        let ctx = default_context(&fd);
        let result = assemble_prompt(&agent, "Do the thing", None, &ctx);

        assert!(!result.contains("## Response Style"));
    }

    #[test]
    fn caveman_some_injects_preamble_between_handoff_and_signals() {
        let agent = make_agent(vec![("PASS", "ok")]);
        let fd = default_feature_dir();
        let mut ctx = default_context(&fd);
        ctx.caveman = Some(CavemanLevel::Full);
        let result = assemble_prompt(&agent, "Do the thing", None, &ctx);

        let handoff_pos = result.find("## Handoff").unwrap();
        let style_pos = result.find("## Response Style").unwrap();
        let signals_pos = result.find("## Output Signals").unwrap();
        assert!(handoff_pos < style_pos);
        assert!(style_pos < signals_pos);
    }

    #[test]
    fn caveman_preamble_contains_signal_guard() {
        let agent = make_agent(vec![("PASS", "ok")]);
        let fd = default_feature_dir();
        let mut ctx = default_context(&fd);
        ctx.caveman = Some(CavemanLevel::Full);
        let result = assemble_prompt(&agent, "Do the thing", None, &ctx);

        assert!(result.contains(super::super::caveman::SIGNAL_GUARD));
    }

    #[test]
    fn all_six_levels_inject_distinguishing_token() {
        let agent = make_agent(vec![("PASS", "ok")]);
        let fd = default_feature_dir();
        let cases: Vec<(CavemanLevel, &str)> = vec![
            (CavemanLevel::Lite, "full sentences"),
            (CavemanLevel::Full, "smart caveman"),
            (CavemanLevel::Ultra, "Abbreviate"),
            (CavemanLevel::WenyanLite, "之"),
            (CavemanLevel::WenyanFull, "文言文"),
            (CavemanLevel::WenyanUltra, "極簡"),
        ];
        for (level, token) in cases {
            let mut ctx = default_context(&fd);
            ctx.caveman = Some(level);
            let result = assemble_prompt(&agent, "Do the thing", None, &ctx);
            assert!(
                result.contains(token),
                "level {:?} prompt missing token '{}'",
                level,
                token
            );
        }
    }
}
