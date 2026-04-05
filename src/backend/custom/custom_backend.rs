use async_trait::async_trait;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::backend::r#trait::InvokeParams;
use crate::backend::Backend;
use crate::config::{CustomBackendDef, OutputFormat};
use crate::engine::tee_stdout::tee_stdout;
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

    async fn invoke(
        &self,
        prompt: &str,
        _format: OutputFormat,
        streaming: bool,
        params: &InvokeParams,
    ) -> Result<String, BackendError> {
        let mut args = self.invariant_args.clone();

        // Model → --model <value> by convention.
        if let Some(model) = &params.model {
            args.push("--model".to_string());
            args.push(model.clone());
        }

        // Params → --<key> <value>.
        for (key, value) in &params.params {
            args.push(format!("--{key}"));
            args.push(value.clone());
        }

        let mut child = Command::new(&self.command)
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
            tee_stdout(stdout, None).await?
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
