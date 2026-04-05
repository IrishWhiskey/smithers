use std::collections::HashMap;

use super::backend_def::CustomBackendDef;

#[derive(Debug, serde::Deserialize, PartialEq)]
pub struct BackendConfig {
    pub default: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub params: HashMap<String, String>,
    #[serde(default)]
    pub custom: HashMap<String, CustomBackendDef>,
}
