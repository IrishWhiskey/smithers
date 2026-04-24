use std::collections::HashMap;
use std::path::PathBuf;

use indexmap::IndexMap;
use serde::Deserialize;

#[derive(Deserialize, Debug)]
#[serde(untagged)]
pub enum Step {
    Agent(AgentStep),
    Hook(HookStep),
}

/// Per-step upper bound on dispatches, with an overflow route.
///
/// Both fields are required when the `[steps.x.limit]` block appears. Serde's
/// `deny_unknown_fields` + required fields enforce pairing without additional
/// validation logic.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct StepLimit {
    pub max_passes: u32,
    pub overflow: String,
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct AgentStep {
    pub agent: PathBuf,
    #[serde(default)]
    pub backend: Option<BackendStepConfig>,
    pub max_retries: Option<u32>,
    /// Agent transitions are keyed by signal name, so order does not matter.
    /// Using HashMap is intentional — unlike HookStep which uses IndexMap for
    /// positional exit-code-to-signal mapping.
    pub transitions: HashMap<String, String>,
    #[serde(default)]
    pub limit: Option<StepLimit>,
}

/// Per-step backend configuration.
///
/// Supports two TOML forms:
/// - String: `backend = "codex"` (just picks the backend type)
/// - Table:  `[steps.x.backend]` with name, model, params
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum BackendStepConfig {
    /// Just the backend name: `backend = "codex"`
    Name(String),
    /// Full override table:
    /// ```toml
    /// [steps.x.backend]
    /// name = "claude"
    /// model = "opus"
    /// params = { effort = "high" }
    /// ```
    Full(BackendStepOverride),
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct BackendStepOverride {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    /// Engine-level caveman level override for this step. Not forwarded to the
    /// backend CLI. See `docs/design/backend.md`.
    #[serde(default)]
    pub caveman: Option<String>,
    #[serde(default)]
    pub params: HashMap<String, String>,
}

impl BackendStepConfig {
    /// Returns the backend name if explicitly set, or None to use the global default.
    pub fn backend_name(&self) -> Option<&str> {
        match self {
            BackendStepConfig::Name(name) => Some(name),
            BackendStepConfig::Full(full) => full.name.as_deref(),
        }
    }

    /// Returns the model override if set.
    pub fn model(&self) -> Option<&str> {
        match self {
            BackendStepConfig::Name(_) => None,
            BackendStepConfig::Full(full) => full.model.as_deref(),
        }
    }

    /// Returns the params map (empty if string-only form).
    pub fn params(&self) -> &HashMap<String, String> {
        static EMPTY: std::sync::LazyLock<HashMap<String, String>> =
            std::sync::LazyLock::new(HashMap::new);
        match self {
            BackendStepConfig::Name(_) => &EMPTY,
            BackendStepConfig::Full(full) => &full.params,
        }
    }

    /// Returns the caveman level override if set.
    pub fn caveman(&self) -> Option<&str> {
        match self {
            BackendStepConfig::Name(_) => None,
            BackendStepConfig::Full(full) => full.caveman.as_deref(),
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct HookStep {
    pub hook: PathBuf,
    /// Hook transitions use IndexMap because the mapping is positional:
    /// exit code 0 → first key, non-zero → second key. Insertion order matters.
    pub transitions: IndexMap<String, String>,
    #[serde(default)]
    pub limit: Option<StepLimit>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_limit_full_block_parses() {
        let toml = r#"
agent = "agents/reviewer.md"

[transitions]
PASS = "LOOP_COMPLETE"

[limit]
max_passes = 3
overflow = "escalate"
"#;
        let step: AgentStep = toml::from_str(toml).unwrap();
        let lim = step.limit.expect("limit parsed");
        assert_eq!(lim.max_passes, 3);
        assert_eq!(lim.overflow, "escalate");
    }

    #[test]
    fn step_limit_missing_max_passes_errors() {
        let toml = r#"
agent = "agents/reviewer.md"

[transitions]
PASS = "LOOP_COMPLETE"

[limit]
overflow = "escalate"
"#;
        let err = toml::from_str::<AgentStep>(toml).unwrap_err();
        assert!(err.to_string().contains("max_passes"), "got: {err}");
    }

    #[test]
    fn step_limit_missing_overflow_errors() {
        let toml = r#"
agent = "agents/reviewer.md"

[transitions]
PASS = "LOOP_COMPLETE"

[limit]
max_passes = 3
"#;
        let err = toml::from_str::<AgentStep>(toml).unwrap_err();
        assert!(err.to_string().contains("overflow"), "got: {err}");
    }

    #[test]
    fn step_limit_unknown_field_rejected() {
        let toml = r#"
agent = "agents/reviewer.md"

[transitions]
PASS = "LOOP_COMPLETE"

[limit]
max_passes = 3
overflow = "escalate"
bogus = "nope"
"#;
        let err = toml::from_str::<AgentStep>(toml).unwrap_err();
        assert!(err.to_string().contains("bogus"), "got: {err}");
    }

    #[test]
    fn step_without_limit_parses_as_none() {
        let toml = r#"
agent = "agents/reviewer.md"

[transitions]
PASS = "LOOP_COMPLETE"
"#;
        let step: AgentStep = toml::from_str(toml).unwrap();
        assert!(step.limit.is_none());
    }

    #[test]
    fn hook_step_accepts_limit() {
        let toml = r#"
hook = "hooks/check.sh"

[transitions]
PASS = "LOOP_COMPLETE"
FAIL = "code"

[limit]
max_passes = 2
overflow = "abort"
"#;
        let step: HookStep = toml::from_str(toml).unwrap();
        let lim = step.limit.expect("limit parsed");
        assert_eq!(lim.max_passes, 2);
        assert_eq!(lim.overflow, "abort");
    }
}
