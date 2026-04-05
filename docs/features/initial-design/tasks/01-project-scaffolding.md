# Task 01: Project Scaffolding

## Status: Pending

## Description

Set up the Rust project structure: `Cargo.toml`, module directories with `mod.rs` files, and the dual-target layout (`lib.rs` + `main.rs`).

## Dependencies

None — this is the foundation for all other tasks.

## Design References

- DESIGN.md Section 2 (Crate Structure)
- DESIGN.md Section 3 (Dependencies)

## Deliverables

### 1. `Cargo.toml`

Create the crate with these dependencies:

| Crate | Purpose |
|-------|---------|
| `clap` (derive) | CLI argument parsing |
| `serde` + `serde_derive` | Serialization/deserialization |
| `toml` | TOML parsing (config, loops, checkpoints) |
| `serde_yaml` | YAML frontmatter in agent `.md` files |
| `thiserror` | Error type definitions |
| `tokio` (rt, process, io) | Async child process spawning and I/O streaming |
| `indexmap` (with `serde` feature) | Ordered maps for hook transitions and agent outputs |
| `async-trait` | Object-safe async trait methods |

Edition: 2021. Single crate, dual target.

### 2. Module Directories

Create the directory structure with empty `mod.rs` files:

```
src/
  main.rs           # Placeholder: fn main() {}
  lib.rs            # Placeholder: pub mod declarations
  config/
    mod.rs
  agent/
    mod.rs
  workflow/
    mod.rs
  engine/
    mod.rs
  backend/
    mod.rs
    claude_code/
      mod.rs
  validation/
    mod.rs
  checkpoint/
    mod.rs
  init/
    mod.rs
  error/
    mod.rs
```

Each `mod.rs` should be empty (or contain only module declarations) at this stage. The file organization convention is: each public struct, enum, trait, or function gets its own file within the module directory.

## Verification

1. `cargo build` — compiles successfully
2. `cargo test` — runs (no tests yet, but no errors)
3. `cargo clippy` — no warnings
4. `cargo fmt --check` — formatted

## Commit

After verification passes:

```
git add <changed files>
git commit -m 'chore: scaffold project structure with module directories and dependencies'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- The module is `workflow/`, not `loop/` — `loop` is a Rust keyword.
- `lib.rs` declares all top-level modules as `pub mod`.
- `main.rs` depends on `lib.rs` via `use smithers::*` (or specific imports).
