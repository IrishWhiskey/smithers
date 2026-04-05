use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};

/// Reads lines from an async reader, writes each to stdout in real-time,
/// and returns the accumulated output as a String.
pub async fn tee_stdout<R: AsyncRead + Unpin>(reader: R) -> Result<String, std::io::Error> {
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
        stdout.write_all(line.as_bytes()).await?;
        stdout.flush().await?;
        buffer.push_str(&line);
    }
    Ok(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tee_stdout_accumulates_output() {
        let input = b"line one\nline two\n";
        let result = tee_stdout(&input[..]).await.unwrap();
        assert_eq!(result, "line one\nline two\n");
    }

    #[tokio::test]
    async fn tee_stdout_empty_input() {
        let input = b"";
        let result = tee_stdout(&input[..]).await.unwrap();
        assert_eq!(result, "");
    }
}
