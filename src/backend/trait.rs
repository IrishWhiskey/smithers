use std::collections::HashMap;

use async_trait::async_trait;

use crate::config::OutputFormat;
use crate::error::BackendError;

/// Parameters passed to a backend at invocation time.
///
/// These are resolved per-step from the layered config:
/// step overrides > global config defaults > backend impl defaults.
#[derive(Debug, Clone, Default)]
pub struct InvokeParams {
    pub model: Option<String>,
    pub params: HashMap<String, String>,
}

#[async_trait]
pub trait Backend: Send + Sync {
    /// The output formats this backend supports, in order of preference.
    fn supported_formats(&self) -> &[OutputFormat];

    /// The command name for this backend (for validation / PATH checks).
    fn command(&self) -> &str;

    /// Invoke the backend with the given prompt and per-step parameters.
    /// If streaming is enabled, streams raw output to stdout in real-time.
    /// Returns the full captured output for signal parsing.
    async fn invoke(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
        params: &InvokeParams,
    ) -> Result<String, BackendError> {
        self.invoke_quiet(prompt, format, streaming, false, params)
            .await
    }

    /// Like [`invoke`], but with an explicit `quiet` flag. When `quiet` is
    /// true, output is captured but never echoed to stdout — used by the
    /// parallel step, which renders its own progress display instead of
    /// letting concurrent agents write raw output over each other.
    async fn invoke_quiet(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
        quiet: bool,
        params: &InvokeParams,
    ) -> Result<String, BackendError>;
}
