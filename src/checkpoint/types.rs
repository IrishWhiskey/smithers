use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Checkpoint {
    #[serde(rename = "loop")]
    pub loop_name: String,
    pub current_step: String,
    /// The signal name emitted by the last completed step (e.g., "PASS").
    pub last_signal: String,
    pub iteration: u32,
    pub prompt: String,
    /// Per-step completion counter, used by `[steps.x.limit]` overflow routing.
    /// Pre-feature checkpoints load as empty (`#[serde(default)]`), which is a
    /// soft trade-off — resuming a pre-feature run starts counting from zero.
    #[serde(default)]
    pub pass_counts: IndexMap<String, u32>,
}
