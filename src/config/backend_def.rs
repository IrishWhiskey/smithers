/// Definition for a custom (non-built-in) backend.
///
/// Known backends (e.g. "claude") have their command and invariant args
/// baked into code. Custom backends need this explicit definition.
#[derive(Debug, serde::Deserialize, PartialEq, Clone)]
pub struct CustomBackendDef {
    pub command: String,
    #[serde(default)]
    pub invariant_args: Vec<String>,
}
