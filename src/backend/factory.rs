use crate::config::BackendDef;
use crate::error::{BackendError, SmithersError};

use super::claude_code::ClaudeCodeBackend;
use super::Backend;

pub fn create_backend(name: &str, def: &BackendDef) -> Result<Box<dyn Backend>, SmithersError> {
    match name {
        "claude" => Ok(Box::new(ClaudeCodeBackend::new(def))),
        _ => Err(BackendError::UnsupportedBackend { name: name.into() }.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_def() -> BackendDef {
        BackendDef {
            command: "claude".into(),
            args: vec!["--print".into()],
            output_format: None,
            streaming: true,
        }
    }

    #[test]
    fn create_claude_backend_succeeds() {
        let result = create_backend("claude", &test_def());
        assert!(result.is_ok());
    }

    #[test]
    fn create_unknown_backend_returns_error() {
        let result = create_backend("unknown", &test_def());
        let Err(err) = result else {
            panic!("expected error for unknown backend");
        };
        let msg = err.to_string();
        assert!(
            msg.contains("unknown"),
            "error should contain backend name: {msg}"
        );
    }
}
