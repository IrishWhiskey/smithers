use super::backend_config::BackendConfig;

fn default_max_retries() -> u32 {
    5
}

/// Default maximum size (in bytes) for previous step output included in prompts.
///
/// 50 KB is a reasonable balance: enough for substantive agent output while
/// leaving ample room in the backend's context window for the agent prompt
/// body, task prompt, and signal definitions.
const DEFAULT_MAX_OUTPUT_BYTES: usize = 50 * 1024;

fn default_max_output_bytes() -> usize {
    DEFAULT_MAX_OUTPUT_BYTES
}

#[derive(Debug, serde::Deserialize, PartialEq)]
pub struct Config {
    pub backend: BackendConfig,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    /// Maximum number of bytes from the previous step's output to include in
    /// the assembled prompt. Output exceeding this limit is truncated with a
    /// marker. Defaults to 50 KB (`51200`). Set to `0` to disable truncation.
    #[serde(default = "default_max_output_bytes")]
    pub max_output_bytes: usize,
}
