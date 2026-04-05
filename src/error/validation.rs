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

/// Validation errors — expanded in Task 13.
#[derive(thiserror::Error, Debug)]
pub enum ValidationError {
    #[error("entry step '{0}' not found in loop")]
    EntryStepNotFound(String),

    #[error("agent file not found: {0}")]
    AgentFileNotFound(String),
}

/// Validation warnings — expanded in Task 13.
#[derive(thiserror::Error, Debug)]
pub enum ValidationWarning {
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
                ValidationError::AgentFileNotFound("agent.md".into()),
            ],
            warnings: vec![],
        };
        let output = result.to_string();
        assert_eq!(
            output,
            "entry step 'start' not found in loop\nagent file not found: agent.md"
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
