# Developer Guide for AI Agents

## Agent Resources

```
.claude/
└── skills/              # Claude Code skill definitions
    ├── developer/       # Feature implementation
    ├── manager/         # Worktree and merge management
    └── code-reviewer/   # Branch code review

docs/
├── PRD.md               # Product requirements document
├── design/              # Architecture and design documents
└── local/               # Ephemeral working documents (gitignored)
```

## Project Overview

Smithers is a lightweight, Rust-based CLI orchestrator that runs AI agent CLIs in structured state-machine loops. Single crate, dual target (`lib.rs` + `main.rs`).

- **Language**: Rust (2021 edition)
- **Async Runtime**: Tokio (process spawning and I/O streaming)
- **CLI**: Clap (derive macros)
- **Serialization**: Serde + TOML (config, loops, checkpoints) + serde_yaml (agent frontmatter)
- **Error Handling**: thiserror
- **Ordered Maps**: IndexMap (hook exit-code-to-signal mapping)
- **Testing**: `cargo test` (unit + integration with tempdir and mock backends)

## Key Commands

| Command              | Description                         |
| :------------------- | :---------------------------------- |
| `cargo build`        | Build the project                   |
| `cargo test`         | Run all tests                       |
| `cargo run`          | Run the binary                      |
| `cargo clippy`       | Run linter                          |
| `cargo fmt --check`  | Check formatting                    |
| `cargo fmt`          | Fix formatting                      |
| `cargo doc --open`   | Generate and open documentation     |

## Module Layout

```
src/
  main.rs           # CLI entry point (clap)
  lib.rs            # Public API re-exports
  config/           # .smithers/config.toml parsing
  agent/            # Agent .md file parsing (YAML frontmatter + prompt body)
  workflow/         # Loop .toml file parsing (not loop/ — `loop` is a keyword)
  engine/           # State machine executor
  backend/          # Backend trait + Claude Code implementation
  validation/       # Pre-run validation (fail fast)
  checkpoint/       # Checkpoint read/write for resume
  init/             # `smithers init` scaffolding
  error/            # Error types (thiserror)
```

### File Organization

Each module is a **directory** (not a single `.rs` file). Within a module, **each public function, struct, enum, and trait gets its own file**. This keeps files small and minimizes merge conflicts when multiple contributors or agents work concurrently.

Each module's `mod.rs` re-exports public items from its sibling files so external consumers use `crate::engine::run(...)` rather than `crate::engine::run::run(...)`.

## Gotchas

- **`loop` is a Rust keyword**: The loop/workflow module is `workflow/`, not `loop/`.
- **`#[serde(untagged)]` on `Step` enum**: Serde distinguishes agent vs hook steps by presence of `agent` or `hook` key — field ordering matters.
- **`#[serde(flatten)]` on `BackendConfig`**: Allows `[backend.claude]` sections in TOML while `name` lives at the `[backend]` level.
- **IndexMap for hook transitions**: Hook exit-code-to-signal mapping depends on TOML key declaration order. Use `IndexMap`, not `HashMap`.
- **Signal parsing is last-match**: Scan output lines in reverse — agents reason about signals before emitting one.
- **Atomic checkpoint writes**: Write to temp file, then rename. Prevents corruption on kill.
- **No feature directory cleanup**: `smithers run` without `--resume` does NOT delete `features/<name>/`.
- **Git**: Never use `git -C <path>`. Always run git commands from the working directory directly.
- **`caveman` is a typed `[backend]` / `[steps.x.backend]` field**: engine-only setting, not forwarded as a CLI flag. Validation rejects unknown values. Valid levels: `lite`, `full`, `ultra`, `wenyan-lite`, `wenyan-full`, `wenyan-ultra`, `off`.
- **`[steps.x.limit]` pass counter is uniform and checkpoint-committed**: every completed dispatch of a step increments `pass_counts[step]`, regardless of whether the step was reached via transition or via another step's `overflow`. The counter only rises after `write_checkpoint` succeeds, so a crash between step completion and checkpoint rename loses one count (soft cap).

## Git & Branching

- **Branches**: `feat/description` or `fix/issue`. Never work directly on `main`.
- **Commits**: Use [Conventional Commits](https://www.conventionalcommits.org/) format: `type(scope): description`
  - Types: `feat`, `fix`, `docs`, `style`, `refactor`, `test`, `chore`
  - Never reference task numbers in titles
  - Body: 2-5 sentences explaining what and why
  - **Always run `git add` and `git commit` as separate commands** — never chain them
  - **Never use nested commands (`$(...)` or backticks) inside `git commit`** — pass the message as a plain string literal
  - **Always wrap the commit message in single quotes** (e.g., `git commit -m 'feat(scope): description'`)
- **PRs**: Title uses conventional commit format. Body is 3-8 sentences.
- **Merging**: NEVER delete branches after merging. NEVER merge if CI checks have not passed. Use `gh pr merge --squash` without `--delete-branch`.

## Development Workflow

Follow TDD (Red -> Green -> Refactor). Tests go in `tests/` (integration) or inline `#[cfg(test)]` modules (unit). Target **>= 80% coverage** for new logic.

**At the end of every task:**

1. Run `cargo clippy` and `cargo fmt --check`
2. Run `cargo test` — all tests must pass
3. Commit with Conventional Commits: `type(scope): description`

Small, frequent commits make it easier to review, revert, and understand history.
