# Task 05: Workflow (Loop) Parsing

## Status: Pending

## Description

Implement parsing of loop `.toml` files into the `Workflow`, `Step`, `AgentStep`, and `HookStep` structs.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)

## Design References

- DESIGN.md Section 4.3 (Workflow)
- PRD: Loop File Format section

## Deliverables

### 1. `src/workflow/workflow.rs` — `Workflow`

```rust
#[derive(Deserialize)]
pub struct Workflow {
    pub name: String,
    pub entry: String,
    pub max_iterations: u32,
    pub steps: HashMap<String, Step>,
}
```

### 2. `src/workflow/step.rs` — `Step`, `AgentStep`, `HookStep`

```rust
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Step {
    Agent(AgentStep),
    Hook(HookStep),
}

#[derive(Deserialize)]
pub struct AgentStep {
    pub agent: PathBuf,
    pub backend: Option<String>,
    pub max_retries: Option<u32>,
    pub transitions: HashMap<String, String>,
}

#[derive(Deserialize)]
pub struct HookStep {
    pub hook: PathBuf,
    pub transitions: IndexMap<String, String>,
}
```

Key details:
- `Step` uses `#[serde(untagged)]` — serde distinguishes by presence of `agent` or `hook` key
- `HookStep.transitions` uses `IndexMap` for exit-code-to-signal mapping (insertion order matters)
- `AgentStep.transitions` uses `HashMap` (order doesn't matter for agent signals)
- Agent/hook paths are relative to `.smithers/`

### 3. `src/workflow/load.rs` — `load_workflow`

```rust
pub fn load_workflow(path: &Path) -> Result<Workflow, SmithersError>
```

Reads the TOML file, parses it, wraps errors with the file path.

### 4. `src/workflow/mod.rs`

Re-export `Workflow`, `Step`, `AgentStep`, `HookStep`, `load_workflow`.

## Tests (unit, inline `#[cfg(test)]`)

- Parse a valid workflow TOML with agent and hook steps — verify all fields
- Parse step with `backend` override — verify `Some`
- Parse step without `backend` — verify `None`
- Parse step with `max_retries` — verify `Some`
- Parse step without `max_retries` — verify `None`
- Verify `HookStep.transitions` preserves key order (`IndexMap`)
- `#[serde(untagged)]` correctly distinguishes agent vs hook steps
- Malformed TOML returns `WorkflowParse` error
- Step with neither `agent` nor `hook` key fails deserialization
- Parse the TDD workflow example from PRD — verify complete structure

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(workflow): implement loop TOML parsing with untagged step enum'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- **Untagged deserialization caveat**: Error messages on malformed input will reference the last variant tried (`HookStep`), not the intended one. A typo like `agnet = "..."` produces an error about `hook` missing. Acceptable for v1; can be replaced with a custom deserializer later.
- **Unknown fields**: Extra keys (e.g., `max_retries` on a hook step) are silently ignored. This is deliberate — `deny_unknown_fields` is incompatible with `untagged`.
