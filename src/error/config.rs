use std::io;

#[derive(thiserror::Error, Debug)]
pub enum ConfigError {
    #[error("{0}")]
    Io(#[from] io::Error),

    #[error("{0}")]
    Parse(#[from] toml::de::Error),
}
