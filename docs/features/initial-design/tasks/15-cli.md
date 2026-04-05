# Task 15: CLI (`main.rs` and `lib.rs`)

## Status: Pending

## Description

Implement the CLI using `clap` derive macros, wire up `main.rs` to orchestrate the full execution lifecycle, and set up `lib.rs` as the public API surface.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)
- Task 03 (Config — `load_config`)
- Task 05 (Workflow — `load_workflow`)
- Task 12 (`.smithers/` directory discovery)
- Task 13 (Validation)
- Task 14 (Engine)

## Design References

- DESIGN.md Section 11 (CLI Design)
- DESIGN.md Section 18 (Execution Lifecycle)

## Deliverables

### 1. `src/main.rs` — CLI entry point

```rust
#[derive(Parser)]
#[command(name = "smithers")]
enum Cli {
    /// Scaffold a new .smithers/ directory with examples
    Init,
    /// Run a workflow loop
    Run {
        /// Loop definition name (looks in .smithers/loops/<name>.toml)
        #[arg(long = "loop")]
        loop_name: Option<String>,
        /// Feature name (working directory: .smithers/features/<name>/)
        #[arg(long)]
        feature: String,
        /// Resume from last checkpoint
        #[arg(long, default_value_t = false)]
        resume: bool,
    },
}
```

Notes:
- `#[arg(long = "loop")]` is required — without it, clap derives `--loop-name`
- `loop_name` is `Option<String>` because `--resume` can infer the loop from the checkpoint
- If neither `--loop` nor `--resume` is provided, emit a CLI-level error manually (clap can't express this constraint)

### 2. Execution Lifecycle (in `main.rs`)

For `smithers run`:

1. Parse CLI args
2. Find `.smithers/` directory (Task 12)
3. Load config (Task 03)
4. Resolve loop name:
   - If `--loop` provided: use it
   - If `--resume` without `--loop`: load checkpoint, use its `loop_name`
   - If neither: error
5. Load workflow TOML
6. Run pre-run validation (Task 13)
   - On errors: print all, exit code 1
   - On warnings only: print, continue
7. Call `engine::run()` (Task 14)
8. Map results to exit codes

### 3. Exit Codes

| Code | Meaning |
|------|---------|
| 0 | Loop completed successfully (`LOOP_COMPLETE` reached) |
| 1 | Pre-run validation failed |
| 2 | Loop aborted (max iterations or max retries exceeded) |
| 3 | Runtime error (backend crash, I/O failure, etc.) |

Use `std::process::exit()` with the appropriate code.

### 4. `src/lib.rs` — Public API

Re-export all public modules:

```rust
pub mod agent;
pub mod backend;
pub mod checkpoint;
pub mod config;
pub mod engine;
pub mod error;
pub mod init;
pub mod validation;
pub mod workflow;
```

## Tests (unit, inline `#[cfg(test)]`)

- CLI arg parsing: verify `--loop`, `--feature`, `--resume` parse correctly
- Missing `--feature` on `run` → clap error
- Neither `--loop` nor `--resume` → manual error
- `--resume` without `--loop` → accepted (loop inferred from checkpoint)

## Verification

1. `cargo build` — binary compiles
2. `cargo test` — all tests pass
3. `cargo clippy` — no warnings
4. `cargo fmt --check` — formatted
5. `./target/debug/smithers --help` — shows usage

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(cli): implement CLI entry point with clap and exit codes'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.
