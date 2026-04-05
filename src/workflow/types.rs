use std::collections::HashMap;

use serde::Deserialize;

use super::step::Step;

#[derive(Deserialize, Debug)]
pub struct Workflow {
    pub name: String,
    pub entry: String,
    pub max_iterations: u32,
    pub steps: HashMap<String, Step>,
}
