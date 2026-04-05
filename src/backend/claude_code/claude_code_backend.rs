use async_trait::async_trait;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::backend::r#trait::InvokeParams;
use crate::backend::Backend;
use crate::config::OutputFormat;
use crate::engine::tee_stdout::tee_stdout;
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

        // Backend-specific params (e.g. effort).
        for (key, value) in &params.params {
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

    async fn invoke(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
        params: &InvokeParams,
    ) -> Result<String, BackendError> {
        let args = self.build_args(format, params);

        let mut child = Command::new(CLAUDE_COMMAND)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;

        let mut stdin = child.stdin.take().expect("stdin was piped");
        stdin.write_all(prompt.as_bytes()).await?;
        drop(stdin);

        let stdout = child.stdout.take().expect("stdout was piped");

        let buffer = if streaming {
            tee_stdout(stdout, Some(format)).await?
        } else {
            let mut reader = BufReader::new(stdout);
            let mut buf = String::new();
            reader.read_to_string(&mut buf).await?;
            let mut stdout_writer = tokio::io::stdout();
            stdout_writer.write_all(buf.as_bytes()).await?;
            stdout_writer.flush().await?;
            buf
        };

        let status = child.wait().await?;

        match status.code() {
            None => Err(BackendError::ProcessKilled),
            Some(0) => Ok(buffer),
            Some(code) => Err(BackendError::ProcessFailed { code }),
        }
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
