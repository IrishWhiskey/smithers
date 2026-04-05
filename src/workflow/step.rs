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

#[derive(Deserialize, Debug)]
pub struct AgentStep {
    pub agent: PathBuf,
    pub backend: Option<String>,
    pub max_retries: Option<u32>,
    pub transitions: HashMap<String, String>,
}

#[derive(Deserialize, Debug)]
pub struct HookStep {
    pub hook: PathBuf,
    pub transitions: IndexMap<String, String>,
}
