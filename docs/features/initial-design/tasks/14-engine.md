# Task 14: Engine (State Machine Executor)

## Status: Pending

## Description

Implement the core state machine executor — the engine loop that runs agent and hook steps, handles retries, manages transitions, and coordinates all the pieces built in prior tasks.

## Dependencies

- Task 02 (Error Types)
- Task 03 (Config)
- Task 04 (Agent)
- Task 05 (Workflow)
- Task 06 (Checkpoint)
- Task 07 (Backend Trait)
- Task 08 (Claude Code Backend)
- Task 09 (Signal Parsing)
- Task 10 (Hook Exit Code Mapping)
- Task 11 (Prompt Assembly)
- Task 13 (Validation)

## Design References

- DESIGN.md Section 6 (Engine)
- DESIGN.md Section 6.1 (Execution Algorithm)
- DESIGN.md Section 6.2 (Agent Step Execution)
- DESIGN.md Section 6.3 (Hook Step Execution)
- DESIGN.md Section 6.4 (`last_output` Propagation)
- DESIGN.md Section 6.5 (Graceful Shutdown — SIGINT)

## Deliverables

### 1. `src/engine/run.rs` — `run`

```rust
pub async fn run(
    workflow: &Workflow,
    config: &Config,
    smithers_dir: &Path,
    feature: &str,
    resume: bool,
) -> Result<(), SmithersError>
```

Main engine loop algorithm (from DESIGN.md Section 6.1):

1. Install SIGINT handler (shared `AtomicBool` flag)
2. Load all agent files referenced by the workflow
3. Resolve backends for each agent step (via `create_backend` factory)
4. Create `features/<feature>/` directory if needed
5. If `resume`:
   - Load checkpoint
   - Validate loop name matches
   - Resolve next step from `checkpoint.last_signal`
   - Set `iteration = checkpoint.iteration`
6. Else: start at `workflow.entry`, `iteration = 0`
7. Set `last_output = None`
8. Loop while `iteration < workflow.max_iterations`:
   - Increment `iteration`
   - **Agent step**:
     - Retry loop with `max_retries` (step override or config default)
     - Assemble prompt (Task 11)
     - Invoke backend
     - Parse signal (Task 09)
     - On `Ok(signal)`: write checkpoint, set `last_output`, break retry loop
     - On `InvalidSignal` + retries left: increment retries, inject retry context, loop
     - On `BackendError` + retries left: increment retries, loop (no prompt injection)
     - On exhausted retries: return `Err(MaxRetries)`
   - **Hook step**:
     - Spawn hook script (`tokio::process::Command`)
     - Pipe `last_output` to stdin if present, else `/dev/null`
     - Tee stdout to terminal + buffer (same as backend)
     - Stderr inherited
     - Map exit status via `signal_from_exit_status` (Task 10)
     - On `Ok(signal)`: write checkpoint, set `last_output`
     - On `ProcessKilled` or `InsufficientTransitions`: abort
   - Look up transition: if target is `LOOP_COMPLETE`, return `Ok(())`
   - Otherwise, advance to next step
   - **Check SIGINT flag** between steps — if set, write checkpoint and return `Err(Interrupted)`
9. If loop exits normally: return `Err(MaxIterations)`

### 2. `src/engine/mod.rs`

Re-export `run` and the sub-modules (`parse_signal`, `prompt`, `hook_signal`).

### 3. SIGINT Handling

- Use `tokio::signal::ctrl_c()` or a shared `AtomicBool`
- Check the flag **between steps**, not mid-invocation
- The child process receives SIGINT directly (shared process group) — Smithers doesn't forward it
- On flag set: write checkpoint for last successful step, return `Err(Interrupted)`

### 4. Hook Step Execution (inline or separate file)

- Spawn hook via `tokio::process::Command`
- stdin: pipe `last_output` if present, else `/dev/null`
- stdout: piped, tee to terminal + buffer
- stderr: inherited
- Wait for exit, call `signal_from_exit_status`

## Tests (unit, inline `#[cfg(test)]`)

Unit-testing the full engine is complex. Focus on:

- Agent step retry logic: mock backend that fails N times then succeeds → verify correct retry count
- Hook step execution with mock scripts (exit 0, exit 1, killed)
- `last_output` propagation: verify output from step N is passed to step N+1
- Max iterations: set to a small number, verify abort
- LOOP_COMPLETE transition: verify loop exits successfully
- SIGINT flag check between steps

Use `tempdir` for all file operations. Create mock backends as shell scripts for these tests.

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(engine): implement state machine executor with retry and SIGINT handling'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- The engine is sequential — no async concurrency within a run. Steps execute one at a time. `async`/`tokio` is used only for child process I/O.
- **`last_output` on resume**: The checkpoint doesn't store full output. After resume, the first step runs with `last_output = None`. This is acceptable — agents operate on the filesystem.
- **Hook retries**: Hooks are NOT retried (PRD deviation). They are deterministic — re-running produces the same result.
