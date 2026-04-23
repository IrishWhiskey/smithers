use std::collections::HashMap;

use super::backend_def::CustomBackendDef;

#[derive(Debug, serde::Deserialize, PartialEq)]
pub struct BackendConfig {
    pub name: String,
    #[serde(default)]
    pub model: Option<String>,
    /// Engine-level caveman response-style level. Not forwarded to the backend
    /// CLI. See `docs/design/backend.md`.
    #[serde(default)]
    pub caveman: Option<String>,
    #[serde(default)]
    pub params: HashMap<String, String>,
    #[serde(default)]
    pub custom: HashMap<String, CustomBackendDef>,
}
