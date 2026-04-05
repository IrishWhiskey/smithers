# Task 13: Pre-run Validation

## Status: Pending

## Description

Implement the full pre-run validation phase that checks the entire workflow configuration before any backend is invoked. Validation collects all errors and reports them together rather than failing on the first one.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types — `ValidationResult`, `ValidationError`, `ValidationWarning`)
- Task 03 (Config)
- Task 04 (Agent)
- Task 05 (Workflow)
- Task 06 (Checkpoint)

## Design References

- DESIGN.md Section 9 (Pre-run Validation)
- PRD: Pre-run Validation section

## Deliverables

### 1. `src/validation/validate.rs` — `validate`

```rust
pub fn validate(
    config: &Config,
    workflow: &Workflow,
    smithers_dir: &Path,
    resume: Option<&Checkpoint>,
) -> ValidationResult
```

### 2. Validation Checks

All 18 checks from DESIGN.md Section 9:

| # | Check | Severity |
|---|-------|----------|
| 1 | `config.toml` exists and parses | Error |
| 2 | Loop TOML file exists and parses | Error |
| 3 | `entry` step exists in the loop | Error |
| 4 | All agent `.md` files exist and parse (valid frontmatter, >= 1 output) | Error |
| 5 | All hook scripts exist and are executable (`+x`) | Error |
| 6 | Every agent step transition key matches a declared output in the agent's frontmatter | Error |
| 7 | Every declared agent output has a corresponding transition entry (no unhandled signals) | Error |
| 8 | Every transition target is either `LOOP_COMPLETE` or a defined step | Error |
| 9 | Default backend is defined in config | Error |
| 10 | Every per-step `backend` override references a defined backend in config | Error |
| 11 | Backend CLI is found in `PATH` | Error |
| 12 | Hook steps have at least 2 transitions | Error |
| 13 | No step is named `LOOP_COMPLETE` (reserved) | Error |
| 14 | No backend is named `"default"` (conflicts with `#[serde(flatten)]`) | Error |
| 15 | Steps unreachable from `entry` | Warning |
| 16 | On `--resume`: checkpoint file exists for the given feature | Error |
| 17 | On `--resume`: checkpoint's `loop_name` matches `--loop` argument | Error |
| 18 | On `--resume`: checkpoint's `current_step` and transition target exist in loop | Error |

Note: Checks 1-2 happen at load time (before `validate` is called), so the function receives already-parsed `Config` and `Workflow`. The `validate` function performs checks 3-18. Checks 16-18 only run when `resume` is `Some`.

### 3. Graph Reachability (Check #15)

Build an adjacency set from all transition targets. BFS/DFS from `entry`, collecting visited steps. Any step not visited is unreachable → emit a warning.

### 4. `src/validation/mod.rs`

Re-export `validate` and ensure `ValidationError`/`ValidationWarning` enums have all necessary variants.

## Tests (unit, inline `#[cfg(test)]`)

Each validation check should have at least one test. Construct test data programmatically (not from files) for unit tests:

- Check 3: Entry step missing → error
- Check 4: Agent file missing → error; invalid frontmatter → error; no outputs → error
- Check 5: Hook script missing → error; not executable → error
- Check 6: Transition key not in agent outputs → error
- Check 7: Agent output with no transition → error
- Check 8: Transition target is neither LOOP_COMPLETE nor defined step → error
- Check 9: Default backend not in backends map → error
- Check 10: Per-step backend override not in config → error
- Check 11: Backend command not in PATH → error
- Check 12: Hook with < 2 transitions → error
- Check 13: Step named "LOOP_COMPLETE" → error
- Check 14: Backend named "default" → error
- Check 15: Unreachable step → warning (not error)
- Checks 16-18: Various resume checkpoint scenarios
- Valid config → no errors, no warnings
- Multiple errors → all collected, not just the first

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(validation): implement pre-run validation checks'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.
