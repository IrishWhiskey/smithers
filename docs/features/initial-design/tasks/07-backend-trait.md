# Task 07: Backend Trait and Format Negotiation

## Status: Pending

## Description

Define the `Backend` trait and the output format negotiation logic that resolves which format a backend should use.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)
- Task 03 (Config — `OutputFormat`, `BackendDef`)

## Design References

- DESIGN.md Section 5 (Backend Trait)
- DESIGN.md Section 5.1 (Output Format Negotiation)
- DESIGN.md Section 5.2 (Streaming Toggle)

## Deliverables

### 1. `src/backend/trait.rs` — `Backend` trait

```rust
#[async_trait]
pub trait Backend: Send + Sync {
    /// The output formats this backend supports, in order of preference.
    fn supported_formats(&self) -> &[OutputFormat];

    /// Invoke the backend with the given prompt.
    /// If streaming is enabled, streams raw output to stdout in real-time.
    /// Returns the full captured output for signal parsing.
    async fn invoke(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
    ) -> Result<String, BackendError>;
}
```

`Send + Sync` bounds are required for `Box<dyn Backend>` across `.await` points.

### 2. `src/backend/resolve.rs` — `resolve_format`

```rust
pub fn resolve_format(
    backend_def: &BackendDef,
    backend: &dyn Backend,
) -> OutputFormat
```

Algorithm:
1. If `backend_def.output_format` is `Some(format)`, return that format (explicit downgrade)
2. Otherwise, return the first format from `backend.supported_formats()`

### 3. `src/backend/factory.rs` — `create_backend`

```rust
pub fn create_backend(name: &str, def: &BackendDef) -> Result<Box<dyn Backend>, SmithersError>
```

Factory function that maps backend names to implementations. For v1, only `"claude"` is supported — all other names return an error.

### 4. `src/backend/mod.rs`

Re-export `Backend`, `resolve_format`, `create_backend`.

## Tests (unit, inline `#[cfg(test)]`)

- `resolve_format` with explicit `output_format` returns that format regardless of supported_formats
- `resolve_format` with `None` returns first supported format
- `create_backend("claude", ...)` succeeds
- `create_backend("unknown", ...)` returns error

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(backend): define Backend trait and output format negotiation'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- `#[async_trait]` desugars `async fn` into `-> Pin<Box<dyn Future>>` for object safety.
- The engine uses `Box<dyn Backend>` for dynamic dispatch since different steps can use different backends.
- v1 ships with Claude Code only. The trait is designed to accommodate future backends without changes to the engine.
