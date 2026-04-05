use indexmap::IndexMap;
use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct AgentFrontmatter {
    pub name: String,
    pub description: String,
    pub outputs: IndexMap<String, String>,
}
