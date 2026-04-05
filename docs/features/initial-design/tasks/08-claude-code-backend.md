# Task 08: Claude Code Backend Implementation

## Status: Pending

## Description

Implement the `ClaudeCodeBackend` struct that invokes the `claude` CLI, streams output to the terminal, and returns the captured output for signal parsing.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)
- Task 03 (Config — `OutputFormat`)
- Task 07 (Backend Trait)

## Design References

- DESIGN.md Section 5.3 (Supported Backends — Claude Code row)
- DESIGN.md Section 5.4 (Claude Code Implementation)

## Deliverables

### 1. `src/backend/claude_code/claude_code.rs` — `ClaudeCodeBackend`

```rust
pub struct ClaudeCodeBackend {
    command: String,
    args: Vec<String>,
}
```

Constructed from a `BackendDef`.

### 2. `ClaudeCodeBackend::supported_formats`

Returns `&[OutputFormat::Acp, OutputFormat::Json, OutputFormat::Text]`.

Claude Code supports all three formats:
- TEXT: `--print` mode
- JSON: `--output-format json`
- ACP: `--output-format stream-json`

### 3. `ClaudeCodeBackend::invoke`

Algorithm:

1. Build the command args based on the requested `OutputFormat`:
   - Append format-specific flags to the configured `args`
2. Spawn the process via `tokio::process::Command`:
   - stdin: `Stdio::piped()` — prompt is written to stdin
   - stdout: `Stdio::piped()` — captured for signal parsing
   - stderr: `Stdio::inherit()` — passed through to terminal for diagnostics
3. Write the prompt to stdin, then drop/close stdin
4. If `streaming` is true: read stdout line-by-line, write each line to `io::stdout()` AND append to a `String` buffer
5. If `streaming` is false: read all stdout into the buffer, then write it to `io::stdout()` when done
6. Wait for the process to exit
7. Check exit status:
   - `code() == None` (killed by signal) → return `BackendError::ProcessKilled`
   - `code() != 0` → return `BackendError::ProcessFailed { code }`
   - `code() == 0` → return `Ok(buffer)`

### 4. `src/backend/claude_code/mod.rs`

Re-export `ClaudeCodeBackend`.

## Tests (unit, inline `#[cfg(test)]`)

Testing the actual `claude` CLI isn't feasible in unit tests. Instead:

- Test `supported_formats()` returns the correct list
- Test construction from a `BackendDef`
- Integration tests (Task 17) will exercise `invoke` with a mock backend script

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(backend): implement Claude Code backend with streaming'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- **Prompt delivery**: stdin is used instead of CLI args to avoid `ARG_MAX` limits and shell escaping issues.
- **Stderr is inherited**, not captured — backend diagnostics go directly to the terminal and are NOT included in signal parsing.
- **Streaming tee pattern**: stdout is simultaneously displayed and buffered. This is the core I/O pattern for all backend invocations.
- The `command` and `args` come from `BackendDef` in `config.toml`, giving the user full control over how `claude` is invoked.

```
  smithers process
  ┌──────────────────────────────────┐
  │  spawn claude --print            │
  │       stdin  <── prompt          │
  │       stdout ──┬──> terminal     │  (real-time)
  │                └──> buffer       │  (for signal parsing)
  └──────────────────────────────────┘
```
