use async_trait::async_trait;

use crate::backend::r#trait::InvokeParams;
use crate::backend::run_command::run_command;
use crate::backend::Backend;
use crate::config::OutputFormat;
use crate::error::BackendError;

/// The Gemini CLI command name.
const GEMINI_COMMAND: &str = "gemini";

#[derive(Debug, Default)]
pub struct GeminiCliBackend;

impl GeminiCliBackend {
    pub fn new() -> Self {
        Self
    }

    /// Build the full argument list for a Gemini CLI invocation.
    ///
    /// Gemini CLI uses `-p <prompt>` for non-interactive (headless) mode. The
    /// `-p` flag takes a string value (not a boolean); per `gemini --help`,
    /// "Appended to input on stdin (if any)". We pass `-p ""` and rely on the
    /// prompt being piped via stdin by [`run_command`].
    ///
    /// Invariant args (always passed):
    /// - `--yolo` (auto-approve all actions for autonomous operation)
    /// - `-p ""`  (enables headless mode; stdin supplies the prompt text)
    ///
    /// Format-dependent args:
    /// - Text: default (no extra flags)
    /// - JSON: `--output-format json`
    /// - ACP:  `--output-format stream-json`
    ///
    /// Per-step overrides:
    /// - `--model <model>` if model is set
    /// - Generic `effort` param is dropped (Gemini CLI has no reasoning-effort flag).
    /// - Other params are passed as `--<key> <value>`
    fn build_args(&self, format: OutputFormat, params: &InvokeParams) -> Vec<String> {
        let mut args = Vec::new();

        // Invariant args.
        args.push("--yolo".to_string());

        // Headless/non-interactive mode. `-p` requires a string value; the real
        // prompt is piped via stdin and appended.
        args.push("-p".to_string());
        args.push(String::new());

        // Format args.
        match format {
            OutputFormat::Text => {
                // Default text output, no extra flags.
            }
            OutputFormat::Json => {
                args.push("--output-format".to_string());
                args.push("json".to_string());
            }
            OutputFormat::Acp => {
                args.push("--output-format".to_string());
                args.push("stream-json".to_string());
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
                // Gemini CLI has no reasoning-effort flag; drop silently so
                // globally-defined `effort` doesn't break gemini invocations.
                "effort" => {}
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
impl Backend for GeminiCliBackend {
    fn supported_formats(&self) -> &[OutputFormat] {
        // Text first: Gemini's --output-format stream-json is not Claude's ACP
        // schema, so parse_signal_acp would not recognize its message events.
        // Text mode with the standard reverse-scan signal parser is reliable.
        &[OutputFormat::Text, OutputFormat::Json]
    }

    fn command(&self) -> &str {
        GEMINI_COMMAND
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
        run_command(GEMINI_COMMAND, &args, prompt, acp_format, streaming, quiet).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_formats_text_first() {
        let backend = GeminiCliBackend::new();

        // Text first: Gemini's --output-format stream-json is not Claude ACP,
        // so parse_signal_acp could not extract signals from it.
        assert_eq!(
            backend.supported_formats(),
            &[OutputFormat::Text, OutputFormat::Json]
        );
    }

    #[test]
    fn command_returns_gemini() {
        let backend = GeminiCliBackend::new();
        assert_eq!(backend.command(), "gemini");
    }

    #[test]
    fn build_args_text_format_no_overrides() {
        let backend = GeminiCliBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Text, &params);
        assert!(args.contains(&"--yolo".to_string()));
        // -p must be followed by a string value (empty string here).
        let p_idx = args.iter().position(|a| a == "-p").unwrap();
        assert_eq!(args[p_idx + 1], "");
        assert!(!args.contains(&"--model".to_string()));
    }

    #[test]
    fn build_args_drops_effort_param() {
        // Gemini CLI has no reasoning-effort flag; `effort` must be dropped
        // rather than blindly forwarded as `--effort <value>`.
        let backend = GeminiCliBackend::new();
        let mut extra = std::collections::HashMap::new();
        extra.insert("effort".into(), "high".into());
        let params = InvokeParams {
            model: None,
            params: extra,
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        assert!(!args.iter().any(|a| a == "--effort"));
    }

    #[test]
    fn build_args_acp_format_includes_stream_json() {
        let backend = GeminiCliBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Acp, &params);
        assert!(args.contains(&"-p".to_string()));
        assert!(args.contains(&"--output-format".to_string()));
        assert!(args.contains(&"stream-json".to_string()));
    }

    #[test]
    fn build_args_json_format() {
        let backend = GeminiCliBackend::new();
        let params = InvokeParams::default();

        let args = backend.build_args(OutputFormat::Json, &params);
        assert!(args.contains(&"--output-format".to_string()));
        assert!(args.contains(&"json".to_string()));
    }

    #[test]
    fn build_args_with_model() {
        let backend = GeminiCliBackend::new();
        let params = InvokeParams {
            model: Some("gemini-2.5-pro".into()),
            ..Default::default()
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        let model_idx = args.iter().position(|a| a == "--model").unwrap();
        assert_eq!(args[model_idx + 1], "gemini-2.5-pro");
    }

    #[test]
    fn build_args_with_params() {
        let backend = GeminiCliBackend::new();
        let mut extra = std::collections::HashMap::new();
        extra.insert("sandbox".into(), "true".into());
        let params = InvokeParams {
            model: None,
            params: extra,
        };

        let args = backend.build_args(OutputFormat::Text, &params);
        let sandbox_idx = args.iter().position(|a| a == "--sandbox").unwrap();
        assert_eq!(args[sandbox_idx + 1], "true");
    }
}
