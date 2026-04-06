use crate::config::{Config, CustomBackendDef};
use crate::error::{BackendError, SmithersError};

use super::claude_code::ClaudeCodeBackend;
use super::custom::CustomBackend;
use super::Backend;

/// Known (built-in) backend names.
const KNOWN_BACKENDS: &[&str] = &["claude"];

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
                params: HashMap::new(),
                custom: HashMap::new(),
            },
            max_retries: 5,
            max_output_bytes: 50 * 1024,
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
                params: HashMap::new(),
                custom,
            },
            max_retries: 5,
            max_output_bytes: 50 * 1024,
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
    fn is_known_backend_unknown() {
        assert!(!is_known_backend("my-tool"));
    }
}
