# Task 02: Error Types

## Status: Pending

## Description

Define all error types using `thiserror`. These are the foundation for error handling throughout the codebase — most other modules depend on them.

## Dependencies

- Task 01 (Project Scaffolding)

## Design References

- DESIGN.md Section 13 (Error Types)
- DESIGN.md Section 9 (ValidationResult, ValidationError, ValidationWarning)

## Deliverables

### 1. `src/error/smithers.rs` — `SmithersError`

The top-level error enum. Variants:

- `Config(ConfigError)` — `#[from]`
- `Validation(ValidationResult)` — requires manual `Display` on `ValidationResult`
- `AgentParse { path: PathBuf, source: AgentParseError }`
- `WorkflowParse { path: PathBuf, source: toml::de::Error }`
- `MaxRetries { step: String, retries: u32, max_retries: u32 }`
- `MaxIterations { max: u32 }`
- `Backend(BackendError)` — `#[from]`
- `Hook(HookError)` — `#[from]`
- `SmithersDirNotFound`
- `CheckpointNotFound { feature: String }`
- `CheckpointStale { step: String }`
- `Checkpoint(String)`
- `Interrupted`
- `Io(std::io::Error)` — `#[from]`

### 2. `src/error/backend.rs` — `BackendError`

- `ProcessKilled` — process killed by signal (no exit code)
- `ProcessFailed { code: i32 }` — non-zero exit
- `Io(std::io::Error)` — `#[from]`

### 3. `src/error/hook.rs` — `HookError`

- `ProcessKilled` — hook killed by signal
- `InsufficientTransitions` — non-zero exit but < 2 transitions

### 4. `src/error/agent_parse.rs` — `AgentParseError`

- `MissingFrontmatter` — file doesn't start with `---` or missing closing delimiter
- `InvalidYaml(serde_yaml::Error)` — `#[from]`
- `NoOutputs` — frontmatter has no output signals defined

### 5. `src/error/config.rs` — `ConfigError`

- `Io(std::io::Error)` — `#[from]`
- `Parse(toml::de::Error)` — `#[from]`

### 6. `src/error/validation.rs` — `ValidationResult`, `ValidationError`, `ValidationWarning`

```rust
struct ValidationResult {
    errors: Vec<ValidationError>,
    warnings: Vec<ValidationWarning>,
}
```

`ValidationResult` needs a manual `Display` impl that joins errors with newlines and appends warnings prefixed with `"warning: "`. Also add a `has_errors(&self) -> bool` helper.

`ValidationError` and `ValidationWarning` are enums with variants for each validation check (see Task 13 for the full list). For now, define them with a minimal set of variants and expand during Task 13.

### 7. `src/error/mod.rs`

Re-export all public types so consumers use `crate::error::SmithersError`, etc.

## Tests (unit, inline `#[cfg(test)]`)

- `ValidationResult::Display` with errors only — verify format
- `ValidationResult::Display` with errors and warnings — verify warnings prefixed with `"warning: "`
- `ValidationResult::Display` with warnings only — verify format
- `ValidationResult::has_errors()` returns true/false correctly
- `SmithersError` variants produce expected error message strings

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(error): define error types with thiserror'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- Use exact error messages from DESIGN.md Section 13 — they are user-facing and intentionally actionable.
- `SmithersError` is the `Result<T, E>` error type for the public API. Other error types convert into it via `#[from]`.
