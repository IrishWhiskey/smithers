use std::process::ExitStatus;

use indexmap::IndexMap;

use crate::error::HookError;

/// Maps a hook process exit status to a transition signal using IndexMap insertion order.
///
/// Exit code 0 maps to the first transition key (pass), non-zero maps to the second
/// (fail). If the process was killed by an OS signal (`code()` returns `None`), returns
/// `HookError::ProcessKilled`. If there are insufficient transitions for the exit code,
/// returns `HookError::InsufficientTransitions`.
pub fn signal_from_exit_status(
    status: ExitStatus,
    transitions: &IndexMap<String, String>,
) -> Result<String, HookError> {
    let code = status.code().ok_or(HookError::ProcessKilled)?;
    let keys: Vec<&String> = transitions.keys().collect();
    match (code, keys.len()) {
        (0, n) if n >= 1 => Ok(keys[0].clone()),
        (_, n) if n >= 2 => Ok(keys[1].clone()),
        _ => Err(HookError::InsufficientTransitions),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;

    #[cfg(unix)]
    fn exit_status(code: i32) -> ExitStatus {
        ExitStatus::from_raw(code << 8)
    }

    fn two_transitions() -> IndexMap<String, String> {
        let mut map = IndexMap::new();
        map.insert("PASS".to_string(), "step_b".to_string());
        map.insert("FAIL".to_string(), "step_c".to_string());
        map
    }

    fn three_transitions() -> IndexMap<String, String> {
        let mut map = IndexMap::new();
        map.insert("PASS".to_string(), "a".to_string());
        map.insert("FAIL".to_string(), "b".to_string());
        map.insert("RETRY".to_string(), "c".to_string());
        map
    }

    #[test]
    #[cfg(unix)]
    fn exit_0_with_two_transitions_returns_first_key() {
        let result = signal_from_exit_status(exit_status(0), &two_transitions());
        assert_eq!(result.unwrap(), "PASS");
    }

    #[test]
    #[cfg(unix)]
    fn exit_1_with_two_transitions_returns_second_key() {
        let result = signal_from_exit_status(exit_status(1), &two_transitions());
        assert_eq!(result.unwrap(), "FAIL");
    }

    #[test]
    #[cfg(unix)]
    fn exit_0_with_one_transition_returns_that_key() {
        let mut map = IndexMap::new();
        map.insert("DONE".to_string(), "step_x".to_string());
        let result = signal_from_exit_status(exit_status(0), &map);
        assert_eq!(result.unwrap(), "DONE");
    }

    #[test]
    #[cfg(unix)]
    fn exit_1_with_one_transition_returns_insufficient() {
        let mut map = IndexMap::new();
        map.insert("DONE".to_string(), "step_x".to_string());
        let result = signal_from_exit_status(exit_status(1), &map);
        assert!(matches!(result, Err(HookError::InsufficientTransitions)));
    }

    #[test]
    #[cfg(unix)]
    fn exit_0_with_three_transitions_returns_first_key() {
        let result = signal_from_exit_status(exit_status(0), &three_transitions());
        assert_eq!(result.unwrap(), "PASS");
    }

    #[test]
    #[cfg(unix)]
    fn exit_nonzero_with_three_transitions_returns_second_key() {
        let result = signal_from_exit_status(exit_status(1), &three_transitions());
        assert_eq!(result.unwrap(), "FAIL");
    }

    #[test]
    #[cfg(unix)]
    fn various_nonzero_codes_map_to_second_key() {
        let transitions = two_transitions();
        for code in [1, 2, 127] {
            let result = signal_from_exit_status(exit_status(code), &transitions);
            assert_eq!(
                result.unwrap(),
                "FAIL",
                "exit code {code} should map to FAIL"
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn process_killed_by_signal_returns_error() {
        use std::process::Command;

        // Spawn a child that sleeps, then kill it with SIGKILL
        let mut child = Command::new("sleep")
            .arg("60")
            .spawn()
            .expect("failed to spawn sleep");

        unsafe {
            libc::kill(child.id() as i32, libc::SIGKILL);
        }

        let status = child.wait().expect("failed to wait on child");
        assert!(
            status.code().is_none(),
            "killed process should have no exit code"
        );

        let result = signal_from_exit_status(status, &two_transitions());
        assert!(matches!(result, Err(HookError::ProcessKilled)));
    }
}
