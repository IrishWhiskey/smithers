use indexmap::IndexMap;
use serde::Deserialize;

#[derive(Deserialize, Debug)]
pub(crate) struct AgentFrontmatter {
    pub name: String,
    pub description: String,
    pub outputs: IndexMap<String, String>,
}
