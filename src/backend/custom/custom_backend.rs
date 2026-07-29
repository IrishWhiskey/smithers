use async_trait::async_trait;

use crate::backend::r#trait::InvokeParams;
use crate::backend::run_command::run_command;
use crate::backend::Backend;
use crate::config::{CustomBackendDef, OutputFormat};
use crate::error::BackendError;

/// A backend for user-defined (non-built-in) CLI tools.
///
/// Custom backends use the `command` and `invariant_args` from their config
/// definition. `model` is translated to `--model <value>` by convention,
/// and params are translated to `--<key> <value>`.
#[derive(Debug)]
pub struct CustomBackend {
    command: String,
    invariant_args: Vec<String>,
}

impl CustomBackend {
    pub fn new(def: &CustomBackendDef) -> Self {
        Self {
            command: def.command.clone(),
            invariant_args: def.invariant_args.clone(),
        }
    }
}

#[async_trait]
impl Backend for CustomBackend {
    fn supported_formats(&self) -> &[OutputFormat] {
        // Custom backends only support text — we can't assume they handle
        // structured formats.
        &[OutputFormat::Text]
    }

    fn command(&self) -> &str {
        &self.command
    }

    async fn invoke_quiet(
        &self,
        prompt: &str,
        _format: OutputFormat,
        streaming: bool,
        quiet: bool,
        params: &InvokeParams,
    ) -> Result<String, BackendError> {
        let mut args = self.invariant_args.clone();

        // Model → --model <value> by convention.
        if let Some(model) = &params.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }

        // Params → --<key> <value>. Sort for deterministic ordering.
        let mut sorted_params: Vec<_> = params.params.iter().collect();
        sorted_params.sort_by_key(|(k, _)| *k);
        for (key, value) in sorted_params {
            args.push(format!("--{key}"));
            args.push(value.clone());
        }

        run_command(&self.command, &args, prompt, None, streaming, quiet).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_def(command: &str, invariant_args: &[&str]) -> CustomBackendDef {
        CustomBackendDef {
            command: command.into(),
            invariant_args: invariant_args.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn supported_formats_text_only() {
        let def = make_def("my-tool", &[]);
        let backend = CustomBackend::new(&def);
        assert_eq!(backend.supported_formats(), &[OutputFormat::Text]);
    }

    #[test]
    fn command_returns_configured_command() {
        let def = make_def("my-tool", &[]);
        let backend = CustomBackend::new(&def);
        assert_eq!(backend.command(), "my-tool");
    }
}
