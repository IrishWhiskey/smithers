use crate::error::InvalidSignal;

/// Extracts a declared output signal from raw backend output using last-match strategy.
///
/// Iterates over lines in reverse (last match wins), trims whitespace, and checks
/// for an exact match against any signal in `valid_signals`. Returns the first match
/// found scanning from the bottom, or `InvalidSignal` if none is found.
pub fn parse_signal(output: &str, valid_signals: &[&str]) -> Result<String, InvalidSignal> {
    for line in output.lines().rev() {
        let trimmed = line.trim();
        for &signal in valid_signals {
            if trimmed == signal {
                return Ok(signal.to_string());
            }
        }
    }

    Err(InvalidSignal {
        valid: valid_signals.iter().map(|s| s.to_string()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_on_last_line() {
        let output = "Some reasoning text\nPASS";
        assert_eq!(parse_signal(output, &["PASS", "FAIL"]).unwrap(), "PASS");
    }

    #[test]
    fn signal_in_middle_with_text_after() {
        let output = "PASS\nSome trailing text";
        // "Some trailing text" is not a valid signal, but PASS is found scanning from bottom
        assert_eq!(parse_signal(output, &["PASS", "FAIL"]).unwrap(), "PASS");
    }

    #[test]
    fn multiple_signals_last_one_wins() {
        let output = "PASS\nsome text\nFAIL";
        assert_eq!(parse_signal(output, &["PASS", "FAIL"]).unwrap(), "FAIL");
    }

    #[test]
    fn signal_in_prose_then_different_signal_last() {
        let output = "I considered PASS but there are issues\nFAIL";
        // "I considered PASS but..." is not an exact line match
        assert_eq!(parse_signal(output, &["PASS", "FAIL"]).unwrap(), "FAIL");
    }

    #[test]
    fn no_signal_in_output() {
        let output = "Just some text\nNothing relevant here";
        let err = parse_signal(output, &["PASS", "FAIL"]).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn empty_output() {
        let err = parse_signal("", &["PASS", "FAIL"]).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn signal_with_leading_trailing_whitespace() {
        let output = "Some text\n  PASS  \n";
        assert_eq!(parse_signal(output, &["PASS", "FAIL"]).unwrap(), "PASS");
    }

    #[test]
    fn signal_as_substring_not_matched() {
        let output = "PASSING\nFAILURE";
        let err = parse_signal(output, &["PASS", "FAIL"]).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn case_sensitivity() {
        let output = "pass\nfail";
        let err = parse_signal(output, &["PASS", "FAIL"]).unwrap_err();
        assert_eq!(err.valid, vec!["PASS", "FAIL"]);
    }

    #[test]
    fn multiple_valid_signals_correct_one_returned() {
        let output = "Reviewing code...\nLOOP_COMPLETE";
        assert_eq!(
            parse_signal(output, &["PASS", "FAIL", "LOOP_COMPLETE"]).unwrap(),
            "LOOP_COMPLETE"
        );
    }
}
