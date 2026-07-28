use std::collections::HashMap;
use std::path::PathBuf;

use indexmap::IndexMap;
use serde::Deserialize;

#[derive(Deserialize, Debug)]
#[serde(untagged)]
pub enum Step {
    Parallel(ParallelStep),
    Agent(AgentStep),
    Hook(HookStep),
}

/// Runs multiple instances of the same agent concurrently, one per item in a
/// work queue.
///
/// The `queue_file` is a JSON file (relative to the feature directory)
/// containing an array of work items under `queue_field`. Each item is
/// written to `item_file` and handed to a separate agent invocation; up to
/// `max_concurrent` invocations run at once. All items share the same agent
/// definition, backend, and task prompt.
///
/// ```toml
/// [steps.audit_all]
/// parallel = "agents/audit_controller.md"
/// queue_file = "artifacts/controller_queue.json"
/// queue_field = "remaining"
/// item_file = "artifacts/current_item.json"
/// max_concurrent = 4
///
/// [steps.audit_all.backend]
/// model = "opus"
///
/// [steps.audit_all.transitions]
/// ALL_COMPLETE = "cross_check"
/// ```
#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct ParallelStep {
    /// Path to the agent markdown file (same convention as `AgentStep::agent`).
    pub parallel: PathBuf,
    /// Path (relative to the feature dir) to a JSON file containing the work queue.
    pub queue_file: String,
    /// JSON field in the queue file holding the array of items.
    #[serde(default = "default_queue_field")]
    pub queue_field: String,
    /// Path (relative to the feature dir) where each item is written before
    /// its agent invocation. Concurrent invocations get distinct files derived
    /// from this base name.
    #[serde(default = "default_item_file")]
    pub item_file: String,
    /// Maximum number of concurrent agent invocations.
    #[serde(default = "default_max_concurrent")]
    pub max_concurrent: usize,
    #[serde(default)]
    pub backend: Option<BackendStepConfig>,
    /// Per-item retry budget on backend error. Falls back to the global default.
    pub max_retries: Option<u32>,
    pub transitions: HashMap<String, String>,
}

fn default_queue_field() -> String {
    "items".to_string()
}

fn default_item_file() -> String {
    "artifacts/current_item.json".to_string()
}

fn default_max_concurrent() -> usize {
    4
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
}
