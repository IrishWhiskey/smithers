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
}
