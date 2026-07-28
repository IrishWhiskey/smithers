use async_trait::async_trait;

use crate::backend::r#trait::InvokeParams;
use crate::backend::run_command::run_command;
use crate::backend::Backend;
use crate::config::OutputFormat;
use crate::error::BackendError;

/// The Codex CLI command name.
const CODEX_COMMAND: &str = "codex";

/// The Codex non-interactive subcommand.
const CODEX_EXEC_SUBCOMMAND: &str = "exec";

#[derive(Debug, Default)]
pub struct CodexBackend;

impl CodexBackend {
    pub fn new() -> Self {
        Self
    }

    /// Build the full argument list for a Codex CLI invocation.
    ///
    /// Codex uses `codex exec` for non-interactive mode. The prompt is read
    /// from stdin (piped by [`run_command`]); the final `-` argument tells
    /// codex explicitly to consume stdin as the prompt.
    ///
    /// Invariant args (always passed):
    /// - `exec` subcommand
    /// - `--dangerously-bypass-approvals-and-sandbox` — autonomous operation;
    ///   also skips the "trusted directory" git-repo check
    /// - `--color never` — disables ANSI codes so signal parsing can see raw text
    /// - `--ephemeral` — do not persist session files to disk
    /// - trailing `-` — explicit stdin prompt marker
    ///
    /// Format-dependent args:
    /// - Text: (no extra flags)
    /// - JSON: `--json`
    ///
    /// Per-step overrides:
    /// - `--model <model>` if model is set
    /// - Generic `effort` param is translated to `-c model_reasoning_effort=<value>`
    ///   (Codex has no `--effort` flag; reasoning effort is a `-c` config override).
    /// - Other params are passed as `--<key> <value>`
    fn build_args(&self, format: OutputFormat, params: &InvokeParams) -> Vec<String> {
        let mut args = vec![
            CODEX_EXEC_SUBCOMMAND.to_string(),
            "--dangerously-bypass-approvals-and-sandbox".to_string(),
            "--color".to_string(),
            "never".to_string(),
            "--ephemeral".to_string(),
        ];

        // Format args. Codex's --json emits its own JSONL schema (item.completed
        // / turn.completed events) that differs from Claude's ACP schema, so
        // supported_formats lists Text first and Acp is not offered.
        match format {
            OutputFormat::Text => {
                // No extra flags for plain text output.
            }
            OutputFormat::Json | OutputFormat::Acp => {
                args.push("--json".to_string());
            }
        }

        // Model override.
        if let Some(model) = &params.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }

        // Backend-specific params. Sort for deterministic ordering.
        let mut sorted_params: Vec<_> = params.params.iter().collect();
        sorted_params.sort_by_key(|(k, _)| *k);
        for (key, value) in sorted_params {
            match key.as_str() {
                // Codex has no --effort flag; reasoning effort is set via the
                // -c config override.
                "effort" => {
                    args.push("-c".to_string());
                    args.push(format!("model_reasoning_effort={value}"));
                }
                _ => {
                    args.push(format!("--{key}"));
                    args.push(value.clone());
                }
            }
        }

        // Explicit stdin marker (prompt is piped by run_command).
        args.push("-".to_string());

        args
    }
}

#[async_trait]
impl Backend for CodexBackend {
    fn supported_formats(&self) -> &[OutputFormat] {
        // Text first: resolve_format picks the head of this list, and Codex's
        // own --json schema (item.completed / turn.completed events) is not
        // the Claude ACP schema that parse_signal_acp understands. Text mode
        // with --color never yields reliably-parseable output.
        &[OutputFormat::Text, OutputFormat::Json]
    }

    fn command(&self) -> &str {
        CODEX_COMMAND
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
        run_command(CODEX_COMMAND, &args, prompt, acp_format, streaming, quiet).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_formats_text_first() {
        let backend = CodexBackend::new();

        // Text first so resolve_format picks text mode by default: Codex's
        // --json schema is not Claude ACP and parse_signal_acp would not
        // extract signals from it.
        assert_eq!(
            backend.supported_formats(),
            &[OutputFormat::Text, OutputFormat::Json]
        );
    }

    #[test]
    fn command_returns_codex() {
        let backend = CodexBackend::new();
        assert_eq!(backend.command(), "codex");
    }

    #[test]
    fn build_args_starts_with_exec_subcommand() {
        let backend = CodexBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Text, &params);
        assert_eq!(args[0], "exec");
    }

    #[test]
    fn build_args_text_format_no_overrides() {
        let backend = CodexBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Text, &params);
        assert!(args.contains(&"--dangerously-bypass-approvals-and-sandbox".to_string()));
        // ANSI codes would break exact-line signal matching.
        let color_idx = args.iter().position(|a| a == "--color").unwrap();
        assert_eq!(args[color_idx + 1], "never");
        assert!(args.contains(&"--ephemeral".to_string()));
        // Explicit stdin marker must be the final argument.
        assert_eq!(args.last().map(String::as_str), Some("-"));
        assert!(!args.contains(&"--json".to_string()));
        assert!(!args.contains(&"--model".to_string()));
    }

    #[test]
    fn build_args_acp_format_falls_back_to_json() {
        // Acp is not advertised in supported_formats but build_args still
        // handles it defensively by emitting --json.
        let backend = CodexBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Acp, &params);
        assert!(args.contains(&"--json".to_string()));
    }

    #[test]
    fn build_args_json_format() {
        let backend = CodexBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Json, &params);
        assert!(args.contains(&"--json".to_string()));
    }

    #[test]
    fn build_args_with_model() {
        let backend = CodexBackend::new();
        let params = InvokeParams {
            model: Some("o4-mini".into()),
            ..Default::default()
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        let model_idx = args.iter().position(|a| a == "--model").unwrap();
        assert_eq!(args[model_idx + 1], "o4-mini");
    }

    #[test]
    fn build_args_with_params() {
        let backend = CodexBackend::new();
        let mut extra = std::collections::HashMap::new();
        extra.insert("full-auto".into(), "".into());
        let params = InvokeParams {
            model: None,
            params: extra,
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        assert!(args.iter().any(|a| a == "--full-auto"));
    }

    #[test]
    fn build_args_translates_effort_to_config_override() {
        // Codex has no --effort flag; effort must be translated to
        // `-c model_reasoning_effort=<value>`.
        let backend = CodexBackend::new();
        let mut extra = std::collections::HashMap::new();
        extra.insert("effort".into(), "high".into());
        let params = InvokeParams {
            model: None,
            params: extra,
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        assert!(!args.iter().any(|a| a == "--effort"));
        let c_idx = args.iter().position(|a| a == "-c").unwrap();
        assert_eq!(args[c_idx + 1], "model_reasoning_effort=high");
    }
}
