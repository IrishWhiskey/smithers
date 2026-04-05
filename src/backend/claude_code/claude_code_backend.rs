use async_trait::async_trait;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::backend::Backend;
use crate::config::{BackendDef, OutputFormat};
use crate::error::BackendError;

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
        &[OutputFormat::Acp, OutputFormat::Json, OutputFormat::Text]
    }

    async fn invoke(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
    ) -> Result<String, BackendError> {
        let mut args = self.args.clone();
        match format {
            OutputFormat::Text => {
                args.push("--print".to_string());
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
        let mut buffer = String::new();

        if streaming {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            let mut stdout_writer = tokio::io::stdout();
            loop {
                line.clear();
                let bytes_read = reader.read_line(&mut line).await?;
                if bytes_read == 0 {
                    break;
                }
                stdout_writer.write_all(line.as_bytes()).await?;
                stdout_writer.flush().await?;
                buffer.push_str(&line);
            }
        } else {
            let mut reader = BufReader::new(stdout);
            reader.read_to_string(&mut buffer).await?;
            let mut stdout_writer = tokio::io::stdout();
            stdout_writer.write_all(buffer.as_bytes()).await?;
            stdout_writer.flush().await?;
        }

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

    fn make_backend_def(command: &str, args: &[&str]) -> BackendDef {
        BackendDef {
            command: command.to_string(),
            args: args.iter().map(|s| s.to_string()).collect(),
            output_format: None,
            streaming: true,
        }
    }

    #[test]
    fn supported_formats_returns_all_three() {
        let def = make_backend_def("claude", &[]);
        let backend = ClaudeCodeBackend::new(&def);

        assert_eq!(
            backend.supported_formats(),
            &[OutputFormat::Acp, OutputFormat::Json, OutputFormat::Text]
        );
    }

    #[test]
    fn new_from_backend_def() {
        let def = make_backend_def("claude", &["--verbose", "--no-color"]);
        let backend = ClaudeCodeBackend::new(&def);

        assert_eq!(backend.command, "claude");
        assert_eq!(backend.args, vec!["--verbose", "--no-color"]);
    }
}
