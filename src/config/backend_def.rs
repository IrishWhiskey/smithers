use super::output_format::OutputFormat;

fn default_streaming() -> bool {
    true
}

#[derive(Debug, serde::Deserialize, PartialEq)]
pub struct BackendDef {
    pub command: String,
    pub args: Vec<String>,
    #[serde(default)]
    pub output_format: Option<OutputFormat>,
    #[serde(default = "default_streaming")]
    pub streaming: bool,
}
