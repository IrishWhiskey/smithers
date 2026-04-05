# Task 04: Agent File Parsing

## Status: Pending

## Description

Implement parsing of agent `.md` files (YAML frontmatter + prompt body) into the `Agent` struct.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)

## Design References

- DESIGN.md Section 4.2 (Agent)
- DESIGN.md Section 12 (Agent File Parsing)
- PRD: Agent File Format section

## Deliverables

### 1. `src/agent/agent.rs` — `Agent` struct

```rust
pub struct Agent {
    pub name: String,
    pub description: String,
    pub outputs: IndexMap<String, String>,  // signal name -> description
    pub prompt_body: String,                // everything below the frontmatter
}
```

`outputs` uses `IndexMap` to preserve declaration order for deterministic prompt assembly.

### 2. `src/agent/frontmatter.rs` — `AgentFrontmatter`

```rust
#[derive(Deserialize)]
struct AgentFrontmatter {
    name: String,
    description: String,
    outputs: IndexMap<String, String>,
}
```

Internal struct used during parsing, then converted to `Agent`.

### 3. `src/agent/parse.rs` — `parse_agent`

```rust
pub fn parse_agent(content: &str) -> Result<Agent, AgentParseError>
```

Algorithm (from DESIGN.md Section 12):

1. Trim leading whitespace from content
2. Assert content starts with `---`
3. Skip the opening `---` and its trailing newlines
4. Find closing delimiter: `\n---\n` or `\n---\r\n` (must be `---` on its own line — not `----` or `---foo`)
5. Extract YAML between delimiters, deserialize into `AgentFrontmatter`
6. Everything after the closing delimiter is `prompt_body` (trim leading whitespace)
7. Validate at least one output is defined — return `AgentParseError::NoOutputs` if empty

### 4. `src/agent/load.rs` — `load_agent`

```rust
pub fn load_agent(path: &Path) -> Result<Agent, SmithersError>
```

Reads the file, calls `parse_agent`, wraps errors with the file path.

### 5. `src/agent/mod.rs`

Re-export `Agent`, `parse_agent`, `load_agent`.

## Tests (unit, inline `#[cfg(test)]`)

- Parse a valid agent file — verify name, description, outputs, prompt_body
- Parse agent with multiple outputs — verify `IndexMap` order preserved
- Missing opening `---` returns `MissingFrontmatter`
- Missing closing `---` returns `MissingFrontmatter`
- Invalid YAML returns `InvalidYaml`
- Empty outputs map returns `NoOutputs`
- Leading whitespace before `---` is tolerated
- `\r\n` line endings work correctly
- Prompt body with multiple lines and markdown formatting is preserved
- Closing delimiter with extra dashes (`----`) is not treated as a delimiter

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(agent): implement agent .md file parsing with YAML frontmatter'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- No external markdown-frontmatter crate — the format is simple enough to parse directly.
- The `name` field is for logging/errors, not lookup. Agents are referenced by file path in loop TOML.
