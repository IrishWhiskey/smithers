use std::io;
use std::path::PathBuf;

use super::agent_parse::AgentParseError;
use super::backend::BackendError;
use super::config::ConfigError;
use super::hook::HookError;
use super::signal::InvalidSignal;
use super::validation::ValidationResult;

#[derive(thiserror::Error, Debug)]
pub enum SmithersError {
    #[error("configuration error: {0}")]
    Config(#[from] ConfigError),

    #[error("validation failed:\n{0}")]
    Validation(ValidationResult),

    #[error("agent parse error in {path}: {source}")]
    AgentParse {
        path: PathBuf,
        source: AgentParseError,
    },

    #[error("workflow parse error in {path}: {source}")]
    WorkflowParse {
        path: PathBuf,
        source: toml::de::Error,
    },

    #[error("step '{step}' exhausted retries ({retries}/{max_retries}): {last_error}")]
    MaxRetries {
        step: String,
        retries: u32,
        max_retries: u32,
        last_error: String,
    },

    #[error("loop hit max iterations ({max})")]
    MaxIterations { max: u32 },

    #[error("backend error: {0}")]
    Backend(#[from] BackendError),

    #[error("hook error: {0}")]
    Hook(#[from] HookError),

    #[error(".smithers/ directory already exists at {path}")]
    AlreadyInitialized { path: PathBuf },

    #[error("no .smithers/ directory found (run `smithers init` to create one)")]
    SmithersDirNotFound,

    #[error(
        "no checkpoint found for feature '{feature}' — cannot resume a run that never started"
    )]
    CheckpointNotFound { feature: String },

    #[error("checkpoint references step '{step}' which no longer exists in the loop (was the loop TOML edited between runs?)")]
    CheckpointStale { step: String },

    #[error("checkpoint error: {0}")]
    Checkpoint(String),

    #[error("no transition defined for signal '{signal}' in step '{step}'")]
    NoTransitionForSignal { step: String, signal: String },

    #[error("interrupted by user (Ctrl-C)")]
    Interrupted,

    #[error("invalid signal: {0}")]
    InvalidSignal(#[from] InvalidSignal),

    #[error(transparent)]
    Io(#[from] io::Error),

    #[error("{0}")]
    Other(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::validation::{ValidationError, ValidationWarning};

    #[test]
    fn smithers_dir_not_found_message() {
        let err = SmithersError::SmithersDirNotFound;
        assert_eq!(
            err.to_string(),
            "no .smithers/ directory found (run `smithers init` to create one)"
        );
    }

    #[test]
    fn checkpoint_not_found_message() {
        let err = SmithersError::CheckpointNotFound {
            feature: "my-feature".into(),
        };
        assert_eq!(
            err.to_string(),
            "no checkpoint found for feature 'my-feature' — cannot resume a run that never started"
        );
    }

    #[test]
    fn checkpoint_stale_message() {
        let err = SmithersError::CheckpointStale {
            step: "build".into(),
        };
        assert_eq!(
            err.to_string(),
            "checkpoint references step 'build' which no longer exists in the loop (was the loop TOML edited between runs?)"
        );
    }

    #[test]
    fn max_retries_message() {
        let err = SmithersError::MaxRetries {
            step: "compile".into(),
            retries: 3,
            max_retries: 3,
            last_error: "process exited with code 1".into(),
        };
        assert_eq!(
            err.to_string(),
            "step 'compile' exhausted retries (3/3): process exited with code 1"
        );
    }

    #[test]
    fn max_iterations_message() {
        let err = SmithersError::MaxIterations { max: 50 };
        assert_eq!(err.to_string(), "loop hit max iterations (50)");
    }

    #[test]
    fn interrupted_message() {
        let err = SmithersError::Interrupted;
        assert_eq!(err.to_string(), "interrupted by user (Ctrl-C)");
    }

    #[test]
    fn validation_error_message() {
        let result = ValidationResult {
            errors: vec![ValidationError::EntryStepNotFound("start".into())],
            warnings: vec![ValidationWarning::UnreachableStep("orphan".into())],
        };
        let err = SmithersError::Validation(result);
        assert_eq!(
            err.to_string(),
            "validation failed:\nentry step 'start' not found in loop\nwarning: step 'orphan' is unreachable from entry"
        );
    }

    #[test]
    fn config_error_from_toml() {
        let toml_err: Result<toml::Value, _> = toml::from_str("invalid[[[");
        let config_err = ConfigError::Parse(toml_err.unwrap_err());
        let err = SmithersError::Config(config_err);
        assert!(err.to_string().starts_with("configuration error: "));
    }

    #[test]
    fn backend_error_message() {
        let err = SmithersError::Backend(BackendError::ProcessKilled);
        assert_eq!(
            err.to_string(),
            "backend error: process killed by signal (no exit code)"
        );
    }

    #[test]
    fn hook_error_message() {
        let err = SmithersError::Hook(HookError::InsufficientTransitions);
        assert_eq!(
            err.to_string(),
            "hook error: hook exited non-zero but has fewer than 2 transitions — cannot determine fail signal"
        );
    }

    #[test]
    fn no_transition_for_signal_message() {
        let err = SmithersError::NoTransitionForSignal {
            step: "build".into(),
            signal: "UNKNOWN".into(),
        };
        assert_eq!(
            err.to_string(),
            "no transition defined for signal 'UNKNOWN' in step 'build'"
        );
    }
}
