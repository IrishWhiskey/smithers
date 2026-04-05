use async_trait::async_trait;

use crate::backend::Backend;
use crate::config::{BackendDef, OutputFormat};
use crate::error::BackendError;

#[allow(dead_code)]
pub struct ClaudeCodeBackend {
    command: String,
    args: Vec<String>,
}

impl ClaudeCodeBackend {
    pub fn new(def: &BackendDef) -> Self {
        Self {
            command: def.command.clone(),
            args: def.args.clone(),
        }
    }
}

#[async_trait]
impl Backend for ClaudeCodeBackend {
    fn supported_formats(&self) -> &[OutputFormat] {
        &[OutputFormat::Text]
    }

    async fn invoke(
        &self,
        _prompt: &str,
        _format: OutputFormat,
        _streaming: bool,
    ) -> Result<String, BackendError> {
        todo!("Claude Code process spawning implemented in a later task")
    }
}
