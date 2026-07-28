use async_trait::async_trait;

use crate::backend::r#trait::InvokeParams;
use crate::backend::run_command::run_command;
use crate::backend::Backend;
use crate::config::OutputFormat;
use crate::error::BackendError;

/// The OpenCode CLI command name.
const OPENCODE_COMMAND: &str = "opencode";

/// The OpenCode non-interactive subcommand.
const OPENCODE_RUN_SUBCOMMAND: &str = "run";

#[derive(Debug, Default)]
pub struct OpencodeBackend;

impl OpencodeBackend {
    pub fn new() -> Self {
        Self
    }

    /// Build the full argument list for an OpenCode invocation.
    ///
    /// OpenCode uses the `run` subcommand for non-interactive execution. With
    /// no positional message, it reads the prompt from stdin (piped by
    /// [`run_command`]). OpenCode has no `--dangerously-skip-permissions` flag
    /// — the `run` subcommand is already non-interactive.
    ///
    /// Invariant args (always passed):
    /// - `run` subcommand
    ///
    /// Format-dependent args:
    /// - Text: default format (no extra flags)
    /// - JSON: `--format json`
    /// - ACP:  `--format json` (JSON events)
    ///
    /// Per-step overrides:
    /// - `--model <model>` if model is set
    /// - Generic `effort` param is translated to `--variant <value>`
    ///   (OpenCode uses `--variant` for provider-specific reasoning effort).
    /// - Other params are passed as `--<key> <value>`
    fn build_args(&self, format: OutputFormat, params: &InvokeParams) -> Vec<String> {
        let mut args = Vec::new();

        // Subcommand for non-interactive mode.
        args.push(OPENCODE_RUN_SUBCOMMAND.to_string());

        // Format args.
        match format {
            OutputFormat::Text => {
                // Default text output, no extra flags.
            }
            OutputFormat::Json => {
                args.push("--format".to_string());
                args.push("json".to_string());
            }
            OutputFormat::Acp => {
                args.push("--format".to_string());
                args.push("json".to_string());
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
                // OpenCode uses --variant (not --effort) for reasoning effort.
                "effort" => {
                    args.push("--variant".to_string());
                    args.push(value.clone());
                }
                _ => {
                    args.push(format!("--{key}"));
                    args.push(value.clone());
                }
            }
        }

        args
    }
}

#[async_trait]
impl Backend for OpencodeBackend {
    fn supported_formats(&self) -> &[OutputFormat] {
        // Text first: OpenCode's --format json emits its own event schema
        // which is not the Claude ACP schema that parse_signal_acp understands.
        // Text mode uses the standard reverse-scan exact-line signal parser.
        &[OutputFormat::Text, OutputFormat::Json]
    }

    fn command(&self) -> &str {
        OPENCODE_COMMAND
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
        run_command(
            OPENCODE_COMMAND,
            &args,
            prompt,
            acp_format,
            streaming,
            quiet,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_formats_text_first() {
        let backend = OpencodeBackend::new();

        // Text first: OpenCode's --format json is not Claude ACP, so
        // parse_signal_acp could not extract signals from it.
        assert_eq!(
            backend.supported_formats(),
            &[OutputFormat::Text, OutputFormat::Json]
        );
    }

    #[test]
    fn command_returns_opencode() {
        let backend = OpencodeBackend::new();
        assert_eq!(backend.command(), "opencode");
    }

    #[test]
    fn build_args_starts_with_run_subcommand() {
        let backend = OpencodeBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Text, &params);
        assert_eq!(args[0], "run");
    }

    #[test]
    fn build_args_text_format_no_overrides() {
        let backend = OpencodeBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Text, &params);
        // OpenCode has no --dangerously-skip-permissions flag; run is already
        // non-interactive.
        assert!(!args.contains(&"--dangerously-skip-permissions".to_string()));
        // `-p` is not a boolean flag on opencode; it takes a value (password).
        assert!(!args.contains(&"-p".to_string()));
        assert!(!args.contains(&"--model".to_string()));
    }

    #[test]
    fn build_args_acp_format_includes_format_json() {
        let backend = OpencodeBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Acp, &params);
        let idx = args.iter().position(|a| a == "--format").unwrap();
        assert_eq!(args[idx + 1], "json");
    }

    #[test]
    fn build_args_json_format() {
        let backend = OpencodeBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Json, &params);
        let idx = args.iter().position(|a| a == "--format").unwrap();
        assert_eq!(args[idx + 1], "json");
    }

    #[test]
    fn build_args_with_model() {
        let backend = OpencodeBackend::new();
        let params = InvokeParams {
            model: Some("gpt-4".into()),
            ..Default::default()
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        let model_idx = args.iter().position(|a| a == "--model").unwrap();
        assert_eq!(args[model_idx + 1], "gpt-4");
    }

    #[test]
    fn build_args_translates_effort_to_variant() {
        // OpenCode uses --variant (not --effort) for reasoning effort.
        let backend = OpencodeBackend::new();
        let mut extra = std::collections::HashMap::new();
        extra.insert("effort".into(), "high".into());
        let params = InvokeParams {
            model: None,
            params: extra,
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        assert!(!args.contains(&"--effort".to_string()));
        let variant_idx = args.iter().position(|a| a == "--variant").unwrap();
        assert_eq!(args[variant_idx + 1], "high");
    }

    #[test]
    fn build_args_passes_through_unknown_params() {
        let backend = OpencodeBackend::new();
        let mut extra = std::collections::HashMap::new();
        extra.insert("agent".into(), "reviewer".into());
        let params = InvokeParams {
            model: None,
            params: extra,
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        let idx = args.iter().position(|a| a == "--agent").unwrap();
        assert_eq!(args[idx + 1], "reviewer");
    }
}
