use crate::error::AgentParseError;

use super::frontmatter::AgentFrontmatter;
use super::types::Agent;

/// Parse an agent `.md` file's content into an [`Agent`].
///
/// The file format is YAML frontmatter delimited by `---` lines, followed by
/// a markdown prompt body.
pub fn parse_agent(content: &str) -> Result<Agent, AgentParseError> {
    let content = content.trim_start();

    if !content.starts_with("---") {
        return Err(AgentParseError::MissingFrontmatter);
    }

    // Skip the opening "---" and its trailing newline(s)
    let after_first = content[3..].trim_start_matches(['\n', '\r']);

    // Find the closing delimiter: must be "---" on its own line
    let end = after_first
        .find("\n---\n")
        .or_else(|| after_first.find("\n---\r\n"))
        .ok_or(AgentParseError::MissingFrontmatter)?;

    let yaml = &after_first[..end];
    let frontmatter: AgentFrontmatter = serde_yaml::from_str(yaml)?;

    // Body starts after the closing "---\n"
    let delim_len = if after_first[end..].starts_with("\n---\r\n") {
        6
    } else {
        5
    };
    let body = after_first[end + delim_len..].trim().to_string();

    if frontmatter.outputs.is_empty() {
        return Err(AgentParseError::NoOutputs);
    }

    Ok(Agent {
        name: frontmatter.name,
        description: frontmatter.description,
        outputs: frontmatter.outputs,
        prompt_body: body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_valid_agent() {
        let content = "\
---
name: coder
description: Writes code
outputs:
  done: Task completed successfully
---

You are a coding agent.
";
        let agent = parse_agent(content).unwrap();
        assert_eq!(agent.name, "coder");
        assert_eq!(agent.description, "Writes code");
        assert_eq!(agent.outputs.len(), 1);
        assert_eq!(agent.outputs["done"], "Task completed successfully");
        assert_eq!(agent.prompt_body, "You are a coding agent.");
    }

    #[test]
    fn parse_multiple_outputs_preserves_order() {
        let content = "\
---
name: reviewer
description: Reviews code
outputs:
  approve: Code looks good
  request_changes: Code needs changes
  escalate: Needs human review
---

Review the code carefully.
";
        let agent = parse_agent(content).unwrap();
        let keys: Vec<&String> = agent.outputs.keys().collect();
        assert_eq!(keys, vec!["approve", "request_changes", "escalate"]);
    }

    #[test]
    fn missing_opening_delimiter() {
        let content = "\
name: coder
description: Writes code
outputs:
  done: Task completed
---

Prompt body.
";
        let err = parse_agent(content).unwrap_err();
        assert!(matches!(err, AgentParseError::MissingFrontmatter));
    }

    #[test]
    fn missing_closing_delimiter() {
        let content = "\
---
name: coder
description: Writes code
outputs:
  done: Task completed
";
        let err = parse_agent(content).unwrap_err();
        assert!(matches!(err, AgentParseError::MissingFrontmatter));
    }

    #[test]
    fn invalid_yaml() {
        let content = "\
---
name: [invalid
---

Body.
";
        let err = parse_agent(content).unwrap_err();
        assert!(matches!(err, AgentParseError::InvalidYaml(_)));
    }

    #[test]
    fn empty_outputs_returns_no_outputs() {
        let content = "\
---
name: coder
description: Writes code
outputs: {}
---

Body.
";
        let err = parse_agent(content).unwrap_err();
        assert!(matches!(err, AgentParseError::NoOutputs));
    }

    #[test]
    fn leading_whitespace_before_delimiter_is_tolerated() {
        let content = "  \n\n\
---
name: coder
description: Writes code
outputs:
  done: Done
---

Body.
";
        let agent = parse_agent(content).unwrap();
        assert_eq!(agent.name, "coder");
    }

    #[test]
    fn crlf_line_endings() {
        let content = "---\r\nname: coder\r\ndescription: Writes code\r\noutputs:\r\n  done: Done\r\n---\r\n\r\nBody.\r\n";
        let agent = parse_agent(content).unwrap();
        assert_eq!(agent.name, "coder");
        assert_eq!(agent.prompt_body, "Body.");
    }

    #[test]
    fn prompt_body_preserves_markdown() {
        let content = "\
---
name: writer
description: Writes docs
outputs:
  done: Finished
---

# Heading

- bullet one
- bullet two

```rust
fn main() {}
```
";
        let agent = parse_agent(content).unwrap();
        assert!(agent.prompt_body.contains("# Heading"));
        assert!(agent.prompt_body.contains("- bullet one"));
        assert!(agent.prompt_body.contains("```rust"));
    }

    #[test]
    fn extra_dashes_not_treated_as_delimiter() {
        let content = "\
---
name: coder
description: Writes code
outputs:
  done: Done
---

Body with ---- horizontal rule.

----

End of body.
";
        let agent = parse_agent(content).unwrap();
        // "----" in the body must not be confused with a frontmatter delimiter
        assert!(agent.prompt_body.contains("----"));
        assert!(agent.prompt_body.contains("End of body."));
    }
}
