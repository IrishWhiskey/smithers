use std::fs;
use std::path::Path;

use crate::error::SmithersError;

const CONFIG_TOML: &str = r#"[backend]
default = "claude"

[backend.claude]
command = "claude"
args = ["--print"]
# output_format = "text"    # Optional: force "acp", "json", or "text" (auto-negotiate if unset)
# streaming = false          # Optional: disable streaming (default: true)

# Global default for agent step retries (overridable per-step in loop TOML)
max_retries = 5
"#;

const AGENT_EXAMPLE: &str = r#"---
name: example
description: An example agent that greets the user
outputs:
  DONE: The greeting has been delivered.
---

# Instructions

Say hello and introduce yourself as a Smithers example agent.
"#;

const LOOP_EXAMPLE: &str = r#"name = "example"
entry = "greet"
max_iterations = 5

[steps.greet]
agent = "agents/example.md"

[steps.greet.transitions]
DONE = "check"

[steps.check]
hook = "hooks/example.sh"

[steps.check.transitions]
PASS = "LOOP_COMPLETE"
FAIL = "greet"
"#;

const HOOK_EXAMPLE: &str = r#"#!/usr/bin/env bash
echo "Hook executed successfully"
exit 0
"#;

const GITIGNORE: &str = "features/\n";

pub fn init(target_dir: &Path) -> Result<(), SmithersError> {
    let smithers_dir = target_dir.join(".smithers");

    if smithers_dir.exists() {
        return Err(SmithersError::AlreadyInitialized { path: smithers_dir });
    }

    // Create directory tree.
    fs::create_dir_all(smithers_dir.join("agents"))?;
    fs::create_dir_all(smithers_dir.join("loops"))?;
    fs::create_dir_all(smithers_dir.join("hooks"))?;

    // Write files.
    fs::write(smithers_dir.join("config.toml"), CONFIG_TOML)?;
    fs::write(
        smithers_dir.join("agents").join("example.md"),
        AGENT_EXAMPLE,
    )?;
    fs::write(
        smithers_dir.join("loops").join("example.toml"),
        LOOP_EXAMPLE,
    )?;

    let hook_path = smithers_dir.join("hooks").join("example.sh");
    fs::write(&hook_path, HOOK_EXAMPLE)?;

    // Mark hook executable on Unix.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook_path, fs::Permissions::from_mode(0o755))?;
    }

    fs::write(smithers_dir.join(".gitignore"), GITIGNORE)?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn init_creates_all_files() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let smithers = tmp.path().join(".smithers");
        assert!(smithers.join("config.toml").is_file());
        assert!(smithers.join("agents").join("example.md").is_file());
        assert!(smithers.join("loops").join("example.toml").is_file());
        assert!(smithers.join("hooks").join("example.sh").is_file());
        assert!(smithers.join(".gitignore").is_file());
    }

    #[test]
    fn init_fails_if_smithers_exists() {
        let tmp = TempDir::new().unwrap();
        fs::create_dir(tmp.path().join(".smithers")).unwrap();

        let err = init(tmp.path()).unwrap_err();
        assert!(
            err.to_string()
                .contains(".smithers/ directory already exists"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn init_writes_correct_config_content() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let content = fs::read_to_string(tmp.path().join(".smithers/config.toml")).unwrap();
        assert_eq!(content, CONFIG_TOML);
    }

    #[test]
    fn init_writes_correct_agent_content() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let content = fs::read_to_string(tmp.path().join(".smithers/agents/example.md")).unwrap();
        assert_eq!(content, AGENT_EXAMPLE);
    }

    #[test]
    fn init_writes_correct_loop_content() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let content = fs::read_to_string(tmp.path().join(".smithers/loops/example.toml")).unwrap();
        assert_eq!(content, LOOP_EXAMPLE);
    }

    #[test]
    fn init_writes_correct_hook_content() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let content = fs::read_to_string(tmp.path().join(".smithers/hooks/example.sh")).unwrap();
        assert_eq!(content, HOOK_EXAMPLE);
    }

    #[cfg(unix)]
    #[test]
    fn init_hook_is_executable() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let meta = fs::metadata(tmp.path().join(".smithers/hooks/example.sh")).unwrap();
        let mode = meta.permissions().mode();
        assert_eq!(mode & 0o755, 0o755, "hook should be executable");
    }

    #[test]
    fn init_gitignore_contains_features() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let content = fs::read_to_string(tmp.path().join(".smithers/.gitignore")).unwrap();
        assert!(content.contains("features/"));
    }

    #[test]
    fn init_config_parses_correctly() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let config = crate::config::load_config(&tmp.path().join(".smithers")).unwrap();
        assert_eq!(config.backend.default, "claude");
        assert_eq!(config.max_retries, 5);
    }

    #[test]
    fn init_agent_parses_correctly() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let content = fs::read_to_string(tmp.path().join(".smithers/agents/example.md")).unwrap();
        let agent = crate::agent::parse_agent(&content).unwrap();
        assert_eq!(agent.name, "example");
        assert!(agent.outputs.contains_key("DONE"));
    }

    #[test]
    fn init_loop_parses_correctly() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let workflow =
            crate::workflow::load_workflow(&tmp.path().join(".smithers/loops/example.toml"))
                .unwrap();
        assert_eq!(workflow.name, "example");
        assert_eq!(workflow.entry, "greet");
    }
}
