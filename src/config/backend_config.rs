use std::collections::HashMap;

use super::backend_def::BackendDef;

#[derive(Debug, serde::Deserialize, PartialEq)]
pub struct BackendConfig {
    pub default: String,
    #[serde(flatten)]
    pub backends: HashMap<String, BackendDef>,
}
