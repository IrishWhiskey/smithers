use std::io;

#[derive(thiserror::Error, Debug)]
pub enum BackendError {
    #[error("process killed by signal (no exit code)")]
    ProcessKilled,

    #[error("process exited with code {code}")]
    ProcessFailed { code: i32 },

    #[error("unsupported backend: '{name}'")]
    UnsupportedBackend { name: String },

    #[error("backend supports no output formats")]
    NoSupportedFormats,

    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
}
