use std::path::Path;

use crate::error::SmithersError;

use super::parse::parse_agent;
use super::types::Agent;

/// Load and parse an agent `.md` file from disk.
pub fn load_agent(path: &Path) -> Result<Agent, SmithersError> {
    let content = std::fs::read_to_string(path).map_err(SmithersError::Io)?;

    parse_agent(&content).map_err(|source| SmithersError::AgentParse {
        path: path.to_path_buf(),
        source,
    })
}
