# Task 06: Checkpoint Read/Write

## Status: Pending

## Description

Implement the `Checkpoint` struct and its read/write operations with atomic writes for crash safety.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)

## Design References

- DESIGN.md Section 4.4 (Checkpoint)
- DESIGN.md Section 10 (Checkpoint and Resume)
- PRD: Persistence and Resume section

## Deliverables

### 1. `src/checkpoint/checkpoint.rs` — `Checkpoint`

```rust
#[derive(Serialize, Deserialize)]
pub struct Checkpoint {
    #[serde(rename = "loop")]
    pub loop_name: String,
    pub current_step: String,
    #[serde(rename = "last_output")]
    pub last_signal: String,
    pub iteration: u32,
}
```

Fields use Rust-friendly names but serialize to the PRD-defined TOML keys via `#[serde(rename)]`.

### 2. `src/checkpoint/write.rs` — `write_checkpoint`

```rust
pub fn write_checkpoint(feature_dir: &Path, checkpoint: &Checkpoint) -> Result<(), SmithersError>
```

Algorithm:
1. Serialize checkpoint to TOML string
2. Write to `<feature_dir>/checkpoint.toml.tmp`
3. Rename to `<feature_dir>/checkpoint.toml`

The write-then-rename is atomic on POSIX filesystems, preventing corruption if killed mid-write.

### 3. `src/checkpoint/read.rs` — `read_checkpoint`

```rust
pub fn read_checkpoint(feature_dir: &Path) -> Result<Checkpoint, SmithersError>
```

Reads `<feature_dir>/checkpoint.toml`, parses it. Returns `SmithersError::CheckpointNotFound` if the file doesn't exist.

### 4. `src/checkpoint/mod.rs`

Re-export `Checkpoint`, `write_checkpoint`, `read_checkpoint`.

## Tests (unit, inline `#[cfg(test)]`)

- Round-trip: write a checkpoint, read it back, verify all fields match
- Verify TOML output uses `loop` and `last_output` keys (not `loop_name` / `last_signal`)
- Read from a hand-written TOML string — verify deserialization
- Read from nonexistent file returns `CheckpointNotFound`
- Verify temp file is cleaned up after successful rename (no `.tmp` file left)
- Write to a directory, verify the file is valid TOML

All tests should use `tempdir` for isolation.

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(checkpoint): implement atomic checkpoint read/write'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- The checkpoint does NOT store `last_output` (the full captured output) — only the signal name. On resume, the first step runs with `last_output = None`. This is a deliberate trade-off to avoid arbitrarily large checkpoint files.
- If Smithers is killed after a step completes but before the checkpoint write, the step will be re-executed on resume (at-least-once semantics).
