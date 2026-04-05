use std::path::Path;

use crate::error::ConfigError;

use super::types::Config;

pub fn load_config(smithers_dir: &Path) -> Result<Config, ConfigError> {
    let path = smithers_dir.join("config.toml");
    let content = std::fs::read_to_string(path)?;
    let config: Config = toml::from_str(&content)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use crate::config::OutputFormat;

    use super::*;

    fn write_config(dir: &Path, content: &str) {
        let path = dir.join("config.toml");
        let mut file = std::fs::File::create(path).unwrap();
        file.write_all(content.as_bytes()).unwrap();
    }

    #[test]
    fn parse_valid_config_with_one_backend() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            max_retries = 3

            [backend]
            default = "claude"

            [backend.claude]
            command = "claude"
            args = ["--verbose"]
            output_format = "text"
            streaming = false
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        assert_eq!(config.max_retries, 3);
        assert_eq!(config.backend.default, "claude");
        assert_eq!(config.backend.backends.len(), 1);

        let claude = &config.backend.backends["claude"];
        assert_eq!(claude.command, "claude");
        assert_eq!(claude.args, vec!["--verbose"]);
        assert_eq!(claude.output_format, Some(OutputFormat::Text));
        assert!(!claude.streaming);
    }

    #[test]
    fn parse_config_with_multiple_backends() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"

            [backend.claude]
            command = "claude"
            args = []

            [backend.codex]
            command = "codex"
            args = ["--full-auto"]
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        assert_eq!(config.backend.backends.len(), 2);
        assert!(config.backend.backends.contains_key("claude"));
        assert!(config.backend.backends.contains_key("codex"));
    }

    #[test]
    fn parse_config_with_omitted_output_format() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"

            [backend.claude]
            command = "claude"
            args = []
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        let claude = &config.backend.backends["claude"];
        assert_eq!(claude.output_format, None);
    }

    #[test]
    fn parse_config_with_output_format_text() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"

            [backend.claude]
            command = "claude"
            args = []
            output_format = "text"
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        let claude = &config.backend.backends["claude"];
        assert_eq!(claude.output_format, Some(OutputFormat::Text));
    }

    #[test]
    fn parse_config_with_omitted_streaming_defaults_true() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"

            [backend.claude]
            command = "claude"
            args = []
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        let claude = &config.backend.backends["claude"];
        assert!(claude.streaming);
    }

    #[test]
    fn parse_config_with_streaming_false() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"

            [backend.claude]
            command = "claude"
            args = []
            streaming = false
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        let claude = &config.backend.backends["claude"];
        assert!(!claude.streaming);
    }

    #[test]
    fn parse_config_with_omitted_max_retries_defaults_five() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"

            [backend.claude]
            command = "claude"
            args = []
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        assert_eq!(config.max_retries, 5);
    }

    #[test]
    fn parse_config_with_max_retries_ten() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            max_retries = 10

            [backend]
            default = "claude"

            [backend.claude]
            command = "claude"
            args = []
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        assert_eq!(config.max_retries, 10);
    }

    #[test]
    fn malformed_toml_returns_config_error_parse() {
        let dir = tempfile::tempdir().unwrap();
        write_config(dir.path(), "this is not valid toml [[[");

        let err = load_config(dir.path()).unwrap_err();
        assert!(
            matches!(err, ConfigError::Parse(_)),
            "expected ConfigError::Parse, got: {err:?}"
        );
    }
}
