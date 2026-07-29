use async_trait::async_trait;

use crate::backend::r#trait::InvokeParams;
use crate::backend::run_command::run_command;
use crate::backend::Backend;
use crate::config::OutputFormat;
use crate::error::BackendError;

/// The Claude Code CLI command name.
const CLAUDE_COMMAND: &str = "claude";

#[derive(Debug, Default)]
pub struct ClaudeCodeBackend;

impl ClaudeCodeBackend {
    pub fn new() -> Self {
        Self
    }

    /// Build the full argument list for a Claude Code invocation.
    ///
    /// Invariant args (always passed):
    /// - `--dangerously-skip-permissions` (required for autonomous operation)
    ///
    /// Format-dependent args:
    /// - Text: `--print`
    /// - JSON: `--output-format json`
    /// - ACP:  `--print --verbose --output-format stream-json`
    ///
    /// Per-step overrides:
    /// - `--model <model>` if model is set
    /// - `--<key> <value>` for each entry in params
    fn build_args(&self, format: OutputFormat, params: &InvokeParams) -> Vec<String> {
        let mut args = Vec::new();

        // Invariant args.
        args.push("--dangerously-skip-permissions".to_string());

        // Format args.
        match format {
            OutputFormat::Text => {
                args.push("--print".to_string());
            }
            OutputFormat::Json => {
                args.push("--output-format".to_string());
                args.push("json".to_string());
            }
            OutputFormat::Acp => {
                args.push("--print".to_string());
                args.push("--verbose".to_string());
                args.push("--output-format".to_string());
                args.push("stream-json".to_string());
            }
        }

        // Model override.
        if let Some(model) = &params.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }

        // Backend-specific params (e.g. effort). Sort for deterministic ordering.
        let mut sorted_params: Vec<_> = params.params.iter().collect();
        sorted_params.sort_by_key(|(k, _)| *k);
        for (key, value) in sorted_params {
            args.push(format!("--{key}"));
            args.push(value.clone());
        }

        args
    }
}

#[async_trait]
impl Backend for ClaudeCodeBackend {
    fn supported_formats(&self) -> &[OutputFormat] {
        &[OutputFormat::Acp, OutputFormat::Json, OutputFormat::Text]
    }

    fn command(&self) -> &str {
        CLAUDE_COMMAND
    }

    async fn invoke_quiet(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
        quiet: bool,
        params: &InvokeParams,
    ) -> Result<String, BackendError> {
        let args = self.build_args(format, params);
        let acp_format = if streaming { Some(format) } else { None };
        run_command(CLAUDE_COMMAND, &args, prompt, acp_format, streaming, quiet).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_formats_returns_all_three() {
        let backend = ClaudeCodeBackend::new();

        assert_eq!(
            backend.supported_formats(),
            &[OutputFormat::Acp, OutputFormat::Json, OutputFormat::Text]
        );
    }

    #[test]
    fn command_returns_claude() {
        let backend = ClaudeCodeBackend::new();
        assert_eq!(backend.command(), "claude");
    }

    #[test]
    fn build_args_text_format_no_overrides() {
        let backend = ClaudeCodeBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Text, &params);
        assert!(args.contains(&"--dangerously-skip-permissions".to_string()));
        assert!(args.contains(&"--print".to_string()));
        assert!(!args.contains(&"--model".to_string()));
    }

    #[test]
    fn build_args_acp_format_includes_print_and_verbose() {
        let backend = ClaudeCodeBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Acp, &params);
        assert!(args.contains(&"--print".to_string()));
        assert!(args.contains(&"--verbose".to_string()));
        assert!(args.contains(&"--output-format".to_string()));
        assert!(args.contains(&"stream-json".to_string()));
    }

    #[test]
    fn build_args_json_format() {
        let backend = ClaudeCodeBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Json, &params);
        assert!(args.contains(&"--output-format".to_string()));
        assert!(args.contains(&"json".to_string()));
    }

    #[test]
    fn build_args_with_model() {
        let backend = ClaudeCodeBackend::new();
        let params = InvokeParams {
            model: Some("opus".into()),
            ..Default::default()
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        let model_idx = args.iter().position(|a| a == "--model").unwrap();
        assert_eq!(args[model_idx + 1], "opus");
    }

    #[test]
    fn build_args_with_params() {
        let backend = ClaudeCodeBackend::new();
        let mut extra = std::collections::HashMap::new();
        extra.insert("effort".into(), "high".into());
        let params = InvokeParams {
            model: None,
            params: extra,
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        let effort_idx = args.iter().position(|a| a == "--effort").unwrap();
        assert_eq!(args[effort_idx + 1], "high");
    }
}
