# Smithers

Simple and lightweight AI agent orchestrator.

Smithers is a Rust CLI that runs AI agent CLIs (like Claude Code, Aider, Goose, and others) in structured, deterministic state-machine loops. Define your agents as Markdown files, wire them into workflows with TOML, and let Smithers handle the orchestration -- retries, signal parsing, checkpoints, and graceful shutdown.

## Why Smithers?

Most agent orchestrators start simple, then accumulate integrations and abstractions (web dashboards, chat bots, plugin frameworks) before the core loop is reliable. Smithers takes the opposite approach: **get the loop right first**. One binary, no hidden state, no magic.

- **Agents** are reusable Markdown prompts with declared output signals
- **Workflows** are TOML state machines that wire agents and shell hooks together
- **Hooks** are plain shell scripts that participate in the loop as first-class steps
- **Backends** are the AI CLIs that Smithers invokes (Claude Code ships with v1)

## Quick Start

### Prerequisites

- [Rust](https://www.rust-lang.org/tools/install) (1.70+)
- [Claude Code](https://docs.anthropic.com/en/docs/claude-code) installed and authenticated

### Install

```bash
cargo install --path .
```

### Initialize a project

```bash
smithers init
```

This creates a `.smithers/` directory with a config, five agents (designer, design reviewer, developer, code reviewer, documenter), and a `simple` loop wiring them into a design-implement-review workflow.

### Run a workflow

```bash
smithers run --loop simple --feature my-feature --prompt "Add OAuth login support"
```

Smithers validates the entire workflow before invoking any backend, then executes the state machine step-by-step. Output streams to your terminal in real-time.

### Resume after interruption

If a run is interrupted (Ctrl-C, crash, etc.), resume from the last checkpoint:

```bash
smithers run --feature my-feature --resume
```

Both `--loop` and `--prompt` are inferred from the checkpoint on resume (they can still be overridden).

## Project Layout

```
.smithers/
  config.toml              # Backend configuration (name, model, params)
  agents/                  # Agent prompt definitions (.md)
  loops/                   # Workflow state machines (.toml)
  hooks/                   # Shell script hooks
  features/                # Per-feature working directories (gitignored)
```

## Configuration

```toml
[backend]
name = "claude"
model = "opus"               # optional global default model

[backend.params]
effort = "high"              # backend-specific key-value pairs

max_retries = 5              # overridable per-step in loop TOML
# max_output_bytes = 51200   # max previous step output in prompts (default 50 KB)
```

Per-step model and params overrides are supported in loop TOML files.

## Exit Codes

| Code | Meaning |
|------|---------|
| 0 | Workflow completed successfully |
| 1 | Validation failed |
| 2 | Loop aborted (max iterations, retries exhausted, or missing transition) |
| 3 | Other runtime error |

## Documentation

- [Product Requirements](docs/PRD.md) -- what Smithers does and why
- [Design](docs/design/) -- architecture, data models, algorithms, and trade-offs

## Development

```bash
cargo build          # Build
cargo test           # Run all tests
cargo clippy         # Lint
cargo fmt --check    # Check formatting
```

## License

MIT — see [LICENSE](LICENSE) for details.
