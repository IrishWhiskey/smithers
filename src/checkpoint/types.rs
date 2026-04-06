use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Checkpoint {
    #[serde(rename = "loop")]
    pub loop_name: String,
    pub current_step: String,
    /// The signal name emitted by the last completed step (e.g., "PASS").
    pub last_signal: String,
    /// The raw stdout output from the last completed step, fed to the next
    /// step on resume so it receives the correct context.
    #[serde(default)]
    pub last_output: String,
    pub iteration: u32,
    pub prompt: String,
}
