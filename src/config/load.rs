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

    use super::*;

    fn write_config(dir: &Path, content: &str) {
        let path = dir.join("config.toml");
        let mut file = std::fs::File::create(path).unwrap();
        file.write_all(content.as_bytes()).unwrap();
    }

    #[test]
    fn parse_minimal_config() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        assert_eq!(config.backend.default, "claude");
        assert_eq!(config.backend.model, None);
        assert_eq!(config.max_retries, 5);
        assert!(config.backend.custom.is_empty());
    }

    #[test]
    fn parse_config_with_global_model() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"
            model = "sonnet"
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        assert_eq!(config.backend.model, Some("sonnet".into()));
    }

    #[test]
    fn parse_config_with_custom_backend() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "claude"

            [backend.custom.my-tool]
            command = "./my-wrapper.sh"
            invariant_args = ["--batch"]
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        assert_eq!(config.backend.custom.len(), 1);
        let def = &config.backend.custom["my-tool"];
        assert_eq!(def.command, "./my-wrapper.sh");
        assert_eq!(def.invariant_args, vec!["--batch"]);
    }

    #[test]
    fn parse_config_with_custom_backend_no_invariant_args() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            [backend]
            default = "my-tool"

            [backend.custom.my-tool]
            command = "my-ai-cli"
            "#,
        );

        let config = load_config(dir.path()).unwrap();
        let def = &config.backend.custom["my-tool"];
        assert_eq!(def.command, "my-ai-cli");
        assert!(def.invariant_args.is_empty());
    }

    #[test]
    fn parse_config_with_max_retries_override() {
        let dir = tempfile::tempdir().unwrap();
        write_config(
            dir.path(),
            r#"
            max_retries = 10

            [backend]
            default = "claude"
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
