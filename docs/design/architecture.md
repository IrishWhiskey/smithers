# Architecture

## Goals

Deliver a single Rust binary (`smithers`) that runs AI agent CLIs in a validated, deterministic state-machine loop. The design optimizes for:

- **Correctness before execution** — the entire workflow is validated before any backend is invoked
- **Transparency** — output streams directly to the terminal; no hidden state or implicit behavior
- **Simplicity** — one crate, minimal dependencies, no abstractions beyond what the state machine requires

This document covers the internal architecture, data models, module layout, key algorithms, and trade-offs for the v1 implementation described in the PRD.

---

## Crate Structure

Single crate, dual target — a library (`lib.rs`) and a binary (`main.rs`).

```
smithers/
  Cargo.toml
  src/
    main.rs           # CLI entry point
    lib.rs            # Public API re-exports
    config/           # config.toml parsing
    agent/            # Agent .md file parsing
    workflow/         # Loop .toml file parsing
    engine/           # State machine executor
    backend/          # Backend trait + Claude Code impl
    validation/       # Pre-run validation
    checkpoint/       # Checkpoint read/write
    init/             # `smithers init` scaffolding
    error/            # Error types
```

### File Organization Convention

Each module is a directory (not a single `.rs` file). Within a module directory, **each public function, struct, enum, and trait gets its own file**. This keeps individual files small and minimizes merge conflicts when multiple contributors (or AI agents) work on the same module concurrently.

```
src/engine/
  mod.rs              # Re-exports and private helpers
  run.rs              # Main engine loop
  parse_signal.rs     # Signal parsing (format-aware: ACP, JSON, TEXT)
  prompt.rs           # Prompt assembly (context preamble + truncation)
  hook_signal.rs      # Hook exit-code-to-signal mapping
  format_line.rs      # ACP stream-json formatting for display
  tee_stdout.rs       # Stream output to terminal and buffer
  ...

src/backend/
  mod.rs              # Re-exports
  trait.rs            # Backend trait + InvokeParams
  factory.rs          # Backend factory (known + custom)
  resolve.rs          # Output format resolution
  run_command.rs      # Process spawning and output capture
  claude_code/        # Claude Code implementation
  custom/             # Custom (user-defined) backend implementation
  ...

src/error/
  mod.rs              # Re-exports
  smithers.rs         # SmithersError enum
  backend.rs          # BackendError enum
  hook.rs             # HookError enum
  signal.rs           # InvalidSignal error
  validation.rs       # ValidationError + ValidationWarning enums
  ...
```

Each `mod.rs` re-exports the public items from its sibling files so that external consumers use `crate::engine::run(...)` rather than `crate::engine::run::run(...)`.

The module is named `workflow/` (not `loop/`) because `loop` is a Rust keyword.

### Why a Single Crate

The PRD explicitly scopes v1 to a single crate. A workspace split is listed as a future consideration if heavy dependencies accumulate. For now, one crate keeps the build simple and avoids premature abstraction of the public API boundary.

---

## Dependencies

| Crate | Purpose |
|-------|---------|
| `clap` (derive) | CLI argument parsing |
| `serde` + `serde_derive` | Serialization/deserialization for all config types |
| `toml` | Parsing loop files, config, and checkpoints |
| `serde_yaml` | Parsing YAML frontmatter in agent `.md` files |
| `thiserror` | Ergonomic error type definitions |
| `tokio` (rt, process, io) | Async child process spawning and output streaming |
| `indexmap` | Preserving insertion order for hook exit-code-to-signal mapping |
| `async-trait` | Object-safe async trait methods for `Backend` dynamic dispatch |

No web frameworks, no TUI libraries, no database drivers.
