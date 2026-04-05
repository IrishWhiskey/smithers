use indexmap::IndexMap;

/// An agent parsed from a `.md` file with YAML frontmatter.
///
/// Agents define the prompt and expected output signals for an AI backend.
/// The `outputs` map preserves declaration order for deterministic prompt assembly.
#[derive(Debug)]
pub struct Agent {
    pub name: String,
    pub description: String,
    pub outputs: IndexMap<String, String>,
    pub prompt_body: String,
}
