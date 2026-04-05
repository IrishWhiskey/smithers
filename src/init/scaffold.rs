use std::fs;
use std::path::Path;

use crate::error::SmithersError;

const CONFIG_TOML: &str = include_str!("../../examples/scaffold/config.toml");
const GITIGNORE: &str = include_str!("../../examples/scaffold/.gitignore");

const AGENT_DESIGNER: &str = include_str!("../../examples/scaffold/agents/designer.md");
const AGENT_DESIGN_REVIEWER: &str =
    include_str!("../../examples/scaffold/agents/design_reviewer.md");
const AGENT_DEVELOPER: &str = include_str!("../../examples/scaffold/agents/developer.md");
const AGENT_DOCUMENTER: &str = include_str!("../../examples/scaffold/agents/documenter.md");
const AGENT_CODE_REVIEWER: &str = include_str!("../../examples/scaffold/agents/code_reviewer.md");

const LOOP_SIMPLE: &str = include_str!("../../examples/scaffold/loops/simple.toml");

pub fn init(target_dir: &Path) -> Result<(), SmithersError> {
    let smithers_dir = target_dir.join(".smithers");

    if smithers_dir.exists() {
        return Err(SmithersError::AlreadyInitialized { path: smithers_dir });
    }

    // Create directory tree.
    fs::create_dir_all(smithers_dir.join("agents"))?;
    fs::create_dir_all(smithers_dir.join("loops"))?;
    fs::create_dir_all(smithers_dir.join("hooks"))?;

    // Write config.
    fs::write(smithers_dir.join("config.toml"), CONFIG_TOML)?;

    // Write agents.
    let agents_dir = smithers_dir.join("agents");
    fs::write(agents_dir.join("designer.md"), AGENT_DESIGNER)?;
    fs::write(agents_dir.join("design_reviewer.md"), AGENT_DESIGN_REVIEWER)?;
    fs::write(agents_dir.join("developer.md"), AGENT_DEVELOPER)?;
    fs::write(agents_dir.join("documenter.md"), AGENT_DOCUMENTER)?;
    fs::write(agents_dir.join("code_reviewer.md"), AGENT_CODE_REVIEWER)?;

    // Write loop.
    fs::write(smithers_dir.join("loops").join("simple.toml"), LOOP_SIMPLE)?;

    // Write .gitignore.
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
        assert!(smithers.join("agents").join("designer.md").is_file());
        assert!(smithers.join("agents").join("design_reviewer.md").is_file());
        assert!(smithers.join("agents").join("developer.md").is_file());
        assert!(smithers.join("agents").join("documenter.md").is_file());
        assert!(smithers.join("agents").join("code_reviewer.md").is_file());
        assert!(smithers.join("loops").join("simple.toml").is_file());
        assert!(smithers.join("hooks").is_dir());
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

        let content = fs::read_to_string(tmp.path().join(".smithers/agents/designer.md")).unwrap();
        assert_eq!(content, AGENT_DESIGNER);
    }

    #[test]
    fn init_writes_correct_loop_content() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let content = fs::read_to_string(tmp.path().join(".smithers/loops/simple.toml")).unwrap();
        assert_eq!(content, LOOP_SIMPLE);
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
        assert_eq!(config.backend.name, "claude");
        assert_eq!(config.max_retries, 5);
    }

    #[test]
    fn init_agents_parse_correctly() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let agents_dir = tmp.path().join(".smithers/agents");
        for name in [
            "designer.md",
            "design_reviewer.md",
            "developer.md",
            "documenter.md",
            "code_reviewer.md",
        ] {
            let content = fs::read_to_string(agents_dir.join(name)).unwrap();
            let agent = crate::agent::parse_agent(&content).unwrap();
            assert!(
                !agent.outputs.is_empty(),
                "agent {} should have at least one output",
                name
            );
        }
    }

    #[test]
    fn init_loop_parses_correctly() {
        let tmp = TempDir::new().unwrap();
        init(tmp.path()).unwrap();

        let workflow =
            crate::workflow::load_workflow(&tmp.path().join(".smithers/loops/simple.toml"))
                .unwrap();
        assert_eq!(workflow.name, "simple");
        assert_eq!(workflow.entry, "designer");
        assert_eq!(workflow.max_iterations, 50);
        assert_eq!(workflow.steps.len(), 5);
    }
}
