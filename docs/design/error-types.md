# Error Types

```rust
#[derive(thiserror::Error, Debug)]
enum SmithersError {
    #[error("configuration error: {0}")]
    Config(#[from] ConfigError),

    #[error("validation failed:\n{0}")]
    Validation(ValidationResult),

    #[error("agent parse error in {path}: {source}")]
    AgentParse { path: PathBuf, source: AgentParseError },

    #[error("workflow parse error in {path}: {source}")]
    WorkflowParse { path: PathBuf, source: toml::de::Error },

    #[error("step '{step}' exhausted retries ({retries}/{max_retries}): {last_error}")]
    MaxRetries { step: String, retries: u32, max_retries: u32, last_error: String },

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

    #[error("no checkpoint found for feature '{feature}' — cannot resume a run that never started")]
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
    Io(#[from] std::io::Error),
}

#[derive(thiserror::Error, Debug)]
enum BackendError {
    #[error("process killed by signal (no exit code)")]
    ProcessKilled,

    #[error("process exited with code {code}")]
    ProcessFailed { code: i32 },

    #[error("unsupported backend: '{name}'")]
    UnsupportedBackend { name: String },

    #[error("backend supports no output formats")]
    NoSupportedFormats,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(thiserror::Error, Debug)]
enum HookError {
    #[error("hook process killed by signal (no exit code)")]
    ProcessKilled,

    #[error("hook exited non-zero but has fewer than 2 transitions — cannot determine fail signal")]
    InsufficientTransitions,
}
```

`ValidationResult` requires a manual `Display` implementation since `#[error("validation failed:\n{0}")]` uses it via the format string. The implementation should join all error messages with newlines and append warnings (prefixed with "warning:") after errors.

All errors carry enough context to produce actionable messages. The user should be able to fix the problem from the error alone.
