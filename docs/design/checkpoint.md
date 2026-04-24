# Checkpoint and Resume

## Write Path

After each step completes successfully, the engine writes `checkpoint.toml` atomically:

```rust
fn write_checkpoint(feature_dir: &Path, checkpoint: &Checkpoint) -> Result<()> {
    let content = toml::to_string(checkpoint)?;
    let tmp_path = feature_dir.join("checkpoint.toml.tmp");
    let final_path = feature_dir.join("checkpoint.toml");
    fs::write(&tmp_path, content)?;
    fs::rename(&tmp_path, &final_path)?;
    Ok(())
}
```

Write to a temp file in the same directory, then rename. Rename is atomic on POSIX filesystems, so a kill mid-write cannot produce a corrupt checkpoint.

Note: if the engine successfully executes a step but is killed before the checkpoint write completes, the step will be re-executed on resume. This is at-least-once execution — acceptable because agents operate on the filesystem and can observe prior work.

---

## Read Path (Resume)

When `--resume` is used:

1. Load `checkpoint.toml` from `.smithers/features/<feature>/`
   - If the file does not exist, return `SmithersError::CheckpointNotFound` with a message naming the feature
2. Validate that `checkpoint.loop_name` matches the `--loop` argument (if provided)
3. Validate that `checkpoint.current_step` exists in the current loop definition
4. Resolve the next step by looking up `checkpoint.last_signal` in the transitions of `checkpoint.current_step`
   - If the transition target is a step that no longer exists in the loop, return `SmithersError::CheckpointStale`
5. Set `iteration = checkpoint.iteration`
6. Resolve `prompt` from checkpoint (unless `--prompt` is provided, which overrides)
7. Enter the engine loop at the resolved next step

If the checkpoint indicates the last step produced a signal that maps to `LOOP_COMPLETE`, the run exits immediately — it was already finished.

These checks catch the case where the loop TOML was edited between runs — a checkpoint referencing a deleted step produces a clear error instead of a panic.

Inter-step context is handled via file-based handoff (`handoff.md` in the feature directory), not via the checkpoint. The checkpoint only stores the signal and iteration state needed to determine which step to resume from.

**`prompt` field**: The checkpoint stores the task prompt so that `--resume` can continue with the same task without requiring the user to re-specify `--prompt`. If `--prompt` is provided alongside `--resume`, the flag value takes precedence (same pattern as `--loop`).

**`pass_counts` field**: Maps each step name to how many times it has completed and been checkpoint-committed. Used by the `[steps.x.limit]` overflow check (see `engine.md`). The field is declared `#[serde(default)]`, so pre-feature checkpoints load with an empty map — resuming a pre-feature run starts counting from zero, accepted as a soft trade-off.

Crash semantics: because `pass_counts` is written inside the same checkpoint that records the step completion, a crash between step completion and checkpoint rename loses one count. The cap is therefore a soft upper bound under crash-restart cycles; the run as a whole is still at-least-once.

---

## Fresh Run

Without `--resume`, any existing checkpoint for the feature is overwritten from step one. The `features/<feature>/` directory is created if it doesn't exist but is **not** cleared — agents may have written working files the user wants to keep.
