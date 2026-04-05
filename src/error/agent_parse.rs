#[derive(thiserror::Error, Debug)]
pub enum AgentParseError {
    #[error("missing or malformed YAML frontmatter (expected opening and closing `---`)")]
    MissingFrontmatter,

    #[error("{0}")]
    InvalidYaml(#[from] serde_yaml::Error),

    #[error("agent defines no output signals")]
    NoOutputs,
}
