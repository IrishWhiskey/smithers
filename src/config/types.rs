use super::backend_config::BackendConfig;

fn default_max_retries() -> u32 {
    5
}

#[derive(Debug, serde::Deserialize, PartialEq)]
pub struct Config {
    pub backend: BackendConfig,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
}
