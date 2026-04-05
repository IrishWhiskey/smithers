use async_trait::async_trait;

use crate::config::OutputFormat;
use crate::error::BackendError;

#[async_trait]
pub trait Backend: Send + Sync {
    /// The output formats this backend supports, in order of preference.
    fn supported_formats(&self) -> &[OutputFormat];

    /// Invoke the backend with the given prompt.
    /// If streaming is enabled, streams raw output to stdout in real-time.
    /// Returns the full captured output for signal parsing.
    async fn invoke(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
    ) -> Result<String, BackendError>;
}
