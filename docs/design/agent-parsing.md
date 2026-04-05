# Agent File Parsing

Agent `.md` files use YAML frontmatter delimited by `---` lines.

## Parsing Algorithm

1. Read the file as a UTF-8 string
2. Assert the file starts with `---\n`
3. Find the second `---\n` delimiter
4. Extract the YAML between delimiters, deserialize into the frontmatter struct
5. Everything after the second delimiter is `prompt_body` (trimmed of leading whitespace)

```rust
fn parse_agent(content: &str) -> Result<Agent, AgentParseError> {
    let content = content.trim_start();
    if !content.starts_with("---") {
        return Err(AgentParseError::MissingFrontmatter);
    }
    // Skip the opening "---" and its trailing newline(s)
    let after_first = content[3..].trim_start_matches(['\n', '\r']);
    // Find the closing delimiter: must be "---" on its own line
    let end = after_first.find("\n---\n")
        .or_else(|| after_first.find("\n---\r\n"))
        .ok_or(AgentParseError::MissingFrontmatter)?;
    let yaml = &after_first[..end];
    let frontmatter: AgentFrontmatter = serde_yaml::from_str(yaml)?;
    // Body starts after the closing "---\n"
    let delim_len = if after_first[end..].starts_with("\n---\r\n") { 6 } else { 5 };
    let body = after_first[end + delim_len..].trim_start().to_string();
    // ...
}
```

The closing delimiter match uses `"\n---\n"` (not just `"\n---"`) to avoid false matches on lines like `----` or `---foo`. Both `\n` and `\r\n` line endings are handled for cross-platform compatibility.

No external markdown-frontmatter crate is needed — the format is simple enough to parse directly, and it avoids pulling in a markdown parser as a dependency.
