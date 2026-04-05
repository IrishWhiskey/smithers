use indexmap::IndexMap;
use serde::Deserialize;

use super::step::Step;

#[derive(Deserialize, Debug)]
pub struct Workflow {
    pub name: String,
    pub entry: String,
    pub max_iterations: u32,
    pub steps: IndexMap<String, Step>,
}
