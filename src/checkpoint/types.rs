use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Checkpoint {
    #[serde(rename = "loop")]
    pub loop_name: String,
    pub current_step: String,
    pub last_output: String,
    pub iteration: u32,
    pub prompt: String,
}
