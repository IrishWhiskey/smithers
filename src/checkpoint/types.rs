use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Checkpoint {
    #[serde(rename = "loop")]
    pub loop_name: String,
    pub current_step: String,
    #[serde(rename = "last_output")]
    pub last_signal: String,
    pub iteration: u32,
}
