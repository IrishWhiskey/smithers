# Task 10: Hook Exit Code Mapping

## Status: Pending

## Description

Implement the `signal_from_exit_status` function that maps hook process exit codes to transition signals using `IndexMap` insertion order.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)

## Design References

- DESIGN.md Section 8 (Hook Exit Code Mapping)

## Deliverables

### 1. `src/engine/hook_signal.rs` — `signal_from_exit_status`

```rust
pub fn signal_from_exit_status(
    status: ExitStatus,
    transitions: &IndexMap<String, String>,
) -> Result<String, HookError>
```

Algorithm:
1. Extract exit code from `ExitStatus`:
   - If `code()` returns `None` (killed by OS signal) → return `Err(HookError::ProcessKilled)`
2. Collect transition keys in insertion order
3. Match on `(code, keys.len())`:
   - `(0, n)` where `n >= 1` → return `Ok(keys[0].clone())` (first key = pass)
   - `(non-zero, n)` where `n >= 2` → return `Ok(keys[1].clone())` (second key = fail)
   - Otherwise → return `Err(HookError::InsufficientTransitions)`

## Tests (unit, inline `#[cfg(test)]`)

- Exit 0 with 2 transitions → returns first key
- Exit 1 with 2 transitions → returns second key
- Exit 0 with 1 transition → returns that key
- Exit 1 with 1 transition → returns `InsufficientTransitions`
- Exit 0 with 3+ transitions → returns first key
- Exit non-zero with 3+ transitions → returns second key
- Various non-zero codes (1, 2, 127) all map to second key

Note: Testing the `ProcessKilled` case (signal kill, no exit code) requires platform-specific setup. Include a test on Unix that kills a child process with SIGKILL and verifies the result.

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(engine): implement hook exit code to signal mapping'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.
