#[derive(thiserror::Error, Debug)]
pub enum HookError {
    #[error("hook process killed by signal (no exit code)")]
    ProcessKilled,

    #[error(
        "hook exited non-zero but has fewer than 2 transitions — cannot determine fail signal"
    )]
    InsufficientTransitions,
}
