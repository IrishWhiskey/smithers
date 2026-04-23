use crate::config::{Config, CustomBackendDef};
use crate::error::{BackendError, SmithersError};

use super::claude_code::ClaudeCodeBackend;
use super::codex::CodexBackend;
use super::custom::CustomBackend;
use super::gemini_cli::GeminiCliBackend;
use super::opencode::OpencodeBackend;
use super::Backend;

/// Known (built-in) backend names.
const KNOWN_BACKENDS: &[&str] = &["claude", "opencode", "gemini", "codex"];

/// Returns true if the backend name is a known built-in backend.
pub fn is_known_backend(name: &str) -> bool {
    KNOWN_BACKENDS.contains(&name)
}

/// Create a backend instance by name.
///
/// Known backends (e.g. "claude") are created directly — they bake in their
/// own command and invariant args. Custom backends require a `CustomBackendDef`.
pub fn create_backend(name: &str, config: &Config) -> Result<Box<dyn Backend>, SmithersError> {
    match name {
        "claude" => Ok(Box::new(ClaudeCodeBackend::new())),
        "opencode" => Ok(Box::new(OpencodeBackend::new())),
        "gemini" => Ok(Box::new(GeminiCliBackend::new())),
        "codex" => Ok(Box::new(CodexBackend::new())),
        _ => {
            if let Some(def) = config.backend.custom.get(name) {
                Ok(Box::new(CustomBackend::new(def)))
            } else {
                Err(BackendError::UnsupportedBackend { name: name.into() }.into())
            }
        }
    }
}

/// Look up the custom backend definition, if any.
pub fn get_custom_def<'a>(name: &str, config: &'a Config) -> Option<&'a CustomBackendDef> {
    config.backend.custom.get(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BackendConfig, Config};
    use std::collections::HashMap;

    fn minimal_config() -> Config {
        Config {
            backend: BackendConfig {
                name: "claude".into(),
                model: None,
                caveman: None,
                params: HashMap::new(),
                custom: HashMap::new(),
            },
            max_retries: 5,
        }
    }

    fn config_with_custom(name: &str, command: &str) -> Config {
        let mut custom = HashMap::new();
        custom.insert(
            name.into(),
            CustomBackendDef {
                command: command.into(),
                invariant_args: vec![],
            },
        );
        Config {
            backend: BackendConfig {
                name: "claude".into(),
                model: None,
                caveman: None,
                params: HashMap::new(),
                custom,
            },
            max_retries: 5,
        }
    }

    #[test]
    fn create_claude_backend_succeeds() {
        let config = minimal_config();
        let result = create_backend("claude", &config);
        assert!(result.is_ok());
    }

    #[test]
    fn create_custom_backend_succeeds() {
        let config = config_with_custom("my-tool", "my-ai-cli");
        let result = create_backend("my-tool", &config);
        assert!(result.is_ok());
    }

    #[test]
    fn create_unknown_backend_returns_error() {
        let config = minimal_config();
        let result = create_backend("unknown", &config);
        let Err(err) = result else {
            panic!("expected error for unknown backend");
        };
        let msg = err.to_string();
        assert!(
            msg.contains("unknown"),
            "error should contain backend name: {msg}"
        );
    }

    #[test]
    fn is_known_backend_claude() {
        assert!(is_known_backend("claude"));
    }

    #[test]
    fn create_opencode_backend_succeeds() {
        let config = minimal_config();
        let result = create_backend("opencode", &config);
        assert!(result.is_ok());
        assert_eq!(result.unwrap().command(), "opencode");
    }

    #[test]
    fn create_gemini_backend_succeeds() {
        let config = minimal_config();
        let result = create_backend("gemini", &config);
        assert!(result.is_ok());
        assert_eq!(result.unwrap().command(), "gemini");
    }

    #[test]
    fn create_codex_backend_succeeds() {
        let config = minimal_config();
        let result = create_backend("codex", &config);
        assert!(result.is_ok());
        assert_eq!(result.unwrap().command(), "codex");
    }

    #[test]
    fn is_known_backend_opencode() {
        assert!(is_known_backend("opencode"));
    }

    #[test]
    fn is_known_backend_gemini() {
        assert!(is_known_backend("gemini"));
    }

    #[test]
    fn is_known_backend_codex() {
        assert!(is_known_backend("codex"));
    }

    #[test]
    fn is_known_backend_unknown() {
        assert!(!is_known_backend("my-tool"));
    }
}
