use std::process::Stdio;

use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::config::OutputFormat;
use crate::engine::tee_stdout::tee_stdout;
use crate::error::BackendError;

/// Spawns a process, writes the prompt to stdin, captures stdout, and maps the
/// exit status to a [`BackendError`] if non-zero.
///
/// When `streaming` is true, stdout is captured via [`tee_stdout`] (with
/// optional ACP formatting). When false, stdout is buffered and echoed in one
/// shot — unless `quiet` is true, in which case output is captured silently
/// (used by the parallel step, which handles its own display).
pub async fn run_command(
    command: &str,
    args: &[String],
    prompt: &str,
    format: Option<OutputFormat>,
    streaming: bool,
    quiet: bool,
) -> Result<String, BackendError> {
    let mut child = Command::new(command)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;

    let mut stdin = child.stdin.take().expect("stdin was piped");
    stdin.write_all(prompt.as_bytes()).await?;
    drop(stdin);

    let stdout = child.stdout.take().expect("stdout was piped");

    let buffer = if streaming {
        tee_stdout(stdout, format).await?
    } else {
        let mut reader = BufReader::new(stdout);
        let mut buf = String::new();
        reader.read_to_string(&mut buf).await?;
        if !quiet {
            let mut stdout_writer = tokio::io::stdout();
            stdout_writer.write_all(buf.as_bytes()).await?;
            stdout_writer.flush().await?;
        }
        buf
    };

    let status = child.wait().await?;

    match status.code() {
        None => Err(BackendError::ProcessKilled),
        Some(0) => Ok(buffer),
        Some(code) => Err(BackendError::ProcessFailed { code }),
    }
}
