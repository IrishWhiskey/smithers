use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};

use crate::config::OutputFormat;

use super::format_line::format_acp_line;

/// Reads lines from an async reader, writes each to stdout in real-time,
/// and returns the accumulated raw output as a String.
///
/// When `format` is `Some(OutputFormat::Acp)`, each line is parsed and only
/// human-readable content is displayed. The raw line is always appended to the
/// buffer so that signal parsing works on the original output.
pub async fn tee_stdout<R: AsyncRead + Unpin>(
    reader: R,
    format: Option<OutputFormat>,
) -> Result<String, std::io::Error> {
    let mut buf_reader = BufReader::new(reader);
    let mut buffer = String::new();
    let mut line = String::new();
    let mut stdout = tokio::io::stdout();
    loop {
        line.clear();
        let bytes_read = buf_reader.read_line(&mut line).await?;
        if bytes_read == 0 {
            break;
        }
        buffer.push_str(&line);

        let display = match format {
            Some(OutputFormat::Acp) => format_acp_line(&line),
            _ => Some(line.clone()),
        };
        if let Some(text) = display {
            stdout.write_all(text.as_bytes()).await?;
            stdout.flush().await?;
        }
    }
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tee_stdout_accumulates_output() {
        let input = b"line one\nline two\n";
        let result = tee_stdout(&input[..], None).await.unwrap();
        assert_eq!(result, "line one\nline two\n");
    }

    #[tokio::test]
    async fn tee_stdout_empty_input() {
        let input = b"";
        let result = tee_stdout(&input[..], None).await.unwrap();
        assert_eq!(result, "");
    }

    #[tokio::test]
    async fn tee_stdout_acp_preserves_raw_buffer() {
        let json_line =
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hello"}]}}"#;
        let input = format!("{json_line}\n");
        let result = tee_stdout(input.as_bytes(), Some(OutputFormat::Acp))
            .await
            .unwrap();
        // Raw buffer must contain the original JSON for signal parsing.
        assert!(result.contains(r#""type":"assistant""#));
    }

    #[tokio::test]
    async fn tee_stdout_acp_skips_non_displayable() {
        let json_line = r#"{"type":"system","subtype":"init","session_id":"abc"}"#;
        let input = format!("{json_line}\n");
        let result = tee_stdout(input.as_bytes(), Some(OutputFormat::Acp))
            .await
            .unwrap();
        // Buffer still has the raw line even though display was skipped.
        assert!(result.contains("system"));
    }
}
