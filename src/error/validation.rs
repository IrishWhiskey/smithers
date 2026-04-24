use std::fmt;

#[derive(Debug)]
pub struct ValidationResult {
    pub errors: Vec<ValidationError>,
    pub warnings: Vec<ValidationWarning>,
}

impl ValidationResult {
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

impl fmt::Display for ValidationResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, error) in self.errors.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{error}")?;
        }
        for (i, warning) in self.warnings.iter().enumerate() {
            if !self.errors.is_empty() || i > 0 {
                writeln!(f)?;
            }
            write!(f, "warning: {warning}")?;
        }
        Ok(())
    }
}

/// Validation errors collected during the pre-run validation phase.
#[derive(thiserror::Error, Debug)]
pub enum ValidationError {
    // Check 3
    #[error("entry step '{0}' not found in loop")]
    EntryStepNotFound(String),

    // Check 4
    #[error("agent file not found or unreadable: {path}: {reason}")]
    AgentFileNotFound { path: String, reason: String },

    #[error("agent file failed to parse: {path}: {reason}")]
    AgentParseFailed { path: String, reason: String },

    // Check 5
    #[error("hook script not found: {0}")]
    HookScriptNotFound(String),

    #[error("hook script not executable: {0}")]
    HookScriptNotExecutable(String),

    // Check 6
    #[error("step '{step}': transition key '{key}' not in agent outputs")]
    TransitionKeyNotInOutputs { step: String, key: String },

    // Check 7
    #[error("step '{step}': agent output '{output}' has no transition")]
    OutputWithoutTransition { step: String, output: String },

    // Check 8
    #[error("step '{step}': transition target '{target}' is not a defined step or LOOP_COMPLETE")]
    InvalidTransitionTarget { step: String, target: String },

    // Check 9
    #[error("default backend '{0}' not defined in [backend] section")]
    DefaultBackendNotDefined(String),

    // Check 10
    #[error("step '{step}': backend override '{backend}' not defined in config")]
    BackendOverrideNotDefined { step: String, backend: String },

    // Check 11
    #[error("backend '{backend}': command '{command}' not found in PATH")]
    BackendCliNotFound { backend: String, command: String },

    // Check 12
    #[error("hook step '{step}' has {count} transition(s), need at least 2")]
    HookInsufficientTransitions { step: String, count: usize },

    // Check 13
    #[error("step name '{0}' is reserved (LOOP_COMPLETE)")]
    ReservedStepName(String),

    // Check 17
    #[error("checkpoint loop '{actual}' does not match workflow '{expected}'")]
    CheckpointLoopMismatch { expected: String, actual: String },

    // Check 18
    #[error("checkpoint references step '{0}' which does not exist in loop")]
    CheckpointStepNotFound(String),

    // Typed `caveman` field on `[backend]` / `[steps.x.backend]`.
    #[error("invalid caveman level '{value}'{location}: valid values are lite, full, ultra, wenyan-lite, wenyan-full, wenyan-ultra, off")]
    InvalidCavemanLevel { location: String, value: String },

    // `[steps.x.limit]` block checks.
    #[error("step '{step}': limit.max_passes must be > 0")]
    LimitMaxPassesZero { step: String },

    #[error("step '{step}': limit.overflow cannot target the same step")]
    LimitOverflowSelfLoop { step: String },

    #[error(
        "step '{step}': limit.overflow target '{target}' is not a defined step or LOOP_COMPLETE"
    )]
    LimitOverflowTargetNotFound { step: String, target: String },

    #[error("limit.overflow cycle detected: {}", cycle.join(" -> "))]
    LimitOverflowCycle { cycle: Vec<String> },
}

/// Validation warnings collected during the pre-run validation phase.
#[derive(thiserror::Error, Debug)]
pub enum ValidationWarning {
    // Check 15
    #[error("step '{0}' is unreachable from entry")]
    UnreachableStep(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_errors_only() {
        let result = ValidationResult {
            errors: vec![
                ValidationError::EntryStepNotFound("start".into()),
                ValidationError::AgentFileNotFound {
                    path: "agent.md".into(),
                    reason: "No such file or directory (os error 2)".into(),
                },
            ],
            warnings: vec![],
        };
        let output = result.to_string();
        assert_eq!(
            output,
            "entry step 'start' not found in loop\nagent file not found or unreadable: agent.md: No such file or directory (os error 2)"
        );
    }

    #[test]
    fn display_errors_and_warnings() {
        let result = ValidationResult {
            errors: vec![ValidationError::EntryStepNotFound("start".into())],
            warnings: vec![ValidationWarning::UnreachableStep("orphan".into())],
        };
        let output = result.to_string();
        assert_eq!(
            output,
            "entry step 'start' not found in loop\nwarning: step 'orphan' is unreachable from entry"
        );
    }

    #[test]
    fn display_warnings_only() {
        let result = ValidationResult {
            errors: vec![],
            warnings: vec![ValidationWarning::UnreachableStep("orphan".into())],
        };
        let output = result.to_string();
        assert_eq!(output, "warning: step 'orphan' is unreachable from entry");
    }

    #[test]
    fn has_errors_true() {
        let result = ValidationResult {
            errors: vec![ValidationError::EntryStepNotFound("start".into())],
            warnings: vec![],
        };
        assert!(result.has_errors());
    }

    #[test]
    fn has_errors_false() {
        let result = ValidationResult {
            errors: vec![],
            warnings: vec![],
        };
        assert!(!result.has_errors());
    }
}
