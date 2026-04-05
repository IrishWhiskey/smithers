# Task 17: Integration Tests

## Status: Pending

## Description

Write end-to-end integration tests using mock backends (shell scripts) and real `.smithers/` directory structures in tempdirs. These tests exercise the full lifecycle: config loading, validation, engine execution, checkpoint, and resume.

## Dependencies

- All prior tasks (01–16)

## Design References

- DESIGN.md Section 16 (Testing Strategy)

## Deliverables

### 1. Test Infrastructure

Create `tests/` directory with:

- `tests/common/mod.rs` — shared helpers for setting up `.smithers/` directories in tempdirs
- Mock backend scripts that echo predetermined output:
  ```bash
  #!/usr/bin/env bash
  cat > /dev/null  # consume stdin
  echo "Thinking about it..."
  echo "PASS"
  ```

Configure mock backends in test configs:
```toml
[backend.mock]
command = "bash"
args = ["mock-backend.sh"]
```

### 2. Integration Test Cases

Each test builds a real `.smithers/` directory in a tempdir.

#### Happy Path
- **Full loop run**: entry step → agent → hook → agent → `LOOP_COMPLETE`. Verify exit status and that checkpoint reflects completion.
- **Single agent step loop**: one step that emits `DONE` → `LOOP_COMPLETE`. Simplest possible loop.

#### Retry Behavior
- **Invalid signal then valid**: Mock backend emits garbage on first call, valid signal on second. Verify retry works and final signal is correct.
- **Max retries exceeded**: Mock backend always emits invalid output. Verify abort with `MaxRetries` error.

#### Max Iterations
- **Iteration limit hit**: Loop cycles between two steps indefinitely. Set `max_iterations` low. Verify abort with `MaxIterations`.

#### Checkpoint and Resume
- **Write and resume**: Run a loop that checkpoints mid-way (mock backend that emits a transition signal). Kill after checkpoint. Resume and verify it picks up from the right step.
- **Resume with no checkpoint**: Verify `CheckpointNotFound` error.
- **Resume with stale checkpoint**: Edit the loop TOML to remove the checkpointed step. Verify `CheckpointStale` error.

#### Hook Steps
- **Hook exit 0**: Verify first transition key is followed.
- **Hook exit 1**: Verify second transition key is followed.
- **Hook receives last_output on stdin**: Verify the hook script receives the previous step's output.

#### Validation Rejection
- **Missing agent file**: Reference a nonexistent agent `.md`. Verify validation catches it before engine starts.
- **Invalid transitions**: Transition key doesn't match agent outputs. Verify validation error.
- **Missing backend**: Reference a backend not in config. Verify validation error.

#### Init
- **`smithers init`**: Run init in a tempdir, then run the example loop (if `claude` is not available, at least verify validation passes up to the backend CLI check).

### 3. Test Organization

```
tests/
  common/
    mod.rs            # Shared setup helpers
  integration_test.rs # All integration tests (or split by feature)
```

## Verification

1. `cargo test` — all tests pass (unit + integration)
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'test: add integration tests with mock backends'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- **No mocking the filesystem**: Tests use `tempdir` with real `.smithers/` structures. This keeps tests honest — they exercise the same file I/O paths as production.
- **Mock backends**: Shell scripts configured as backends in `config.toml`. Different scripts simulate different behaviors (success, failure, invalid output).
- **Test isolation**: Each test gets its own tempdir. No shared state between tests.
