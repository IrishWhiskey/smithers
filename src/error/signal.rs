#[derive(thiserror::Error, Debug)]
#[error("no valid signal found in output (expected one of: {valid:?})")]
pub struct InvalidSignal {
    pub valid: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_message() {
        let err = InvalidSignal {
            valid: vec!["PASS".into(), "FAIL".into()],
        };
        assert_eq!(
            err.to_string(),
            r#"no valid signal found in output (expected one of: ["PASS", "FAIL"])"#
        );
    }
}
