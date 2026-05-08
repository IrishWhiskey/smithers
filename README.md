# Smithers

Smithers is a small CLI for running AI coding agents in repeatable workflows.

You define agents as Markdown prompts, connect them with TOML state machines,
and let Smithers handle the boring orchestration work: validation, retries,
signal parsing, checkpoints, hooks, and resume.

## Install

Install the latest published release from crates.io:

```bash
cargo install smithers
```

You also need at least one supported agent CLI installed and authenticated. Built-in
backends are available for:

- `claude`
- `codex`
- `gemini`
- `opencode`

Smithers can also run custom backends configured in `.smithers/config.toml`.

## Quick Start

Create the Smithers project files:

```bash
smithers init
```

This creates a `.smithers/` directory with a default backend config, starter
agents, and a `simple` workflow.

Run the starter workflow:

```bash
smithers run --loop simple --feature add-login --prompt "Add OAuth login support"
```

Smithers validates the full workflow first. If the configuration is valid, it
starts at the workflow entry step and streams agent output to your terminal.

Resume an interrupted run:

```bash
smithers run --feature add-login --resume
```

The loop name and prompt are restored from the checkpoint unless you override
them.

## How It Works

A Smithers workflow is a state machine. Each step is either:

- an agent step, which sends a prompt to an AI CLI and waits for a declared signal
- a hook step, which runs a shell script and maps the exit code to a signal

Signals decide what happens next. A workflow can move from one agent to another,
run tests through a hook, loop back for fixes, or finish with `LOOP_COMPLETE`.

The default `simple` workflow created by `smithers init` follows this path:

```text
designer -> design_reviewer -> developer -> reviewer -> documenter
```

Review steps can send work back for revision before the workflow continues.

## Project Files

`smithers init` creates this structure:

```text
.smithers/
  config.toml      # Backend and retry configuration
  agents/          # Agent prompts with declared output signals
  loops/           # Workflow state machines
  hooks/           # Optional shell scripts used by workflows
  features/        # Per-feature checkpoints and handoff files
```

The `features/` directory is working state and should stay gitignored.

## Configuration

The default config uses Claude:

```toml
[backend]
name = "claude"
model = "opus"

[backend.params]
effort = "high"

# Global default, overridable per step.
max_retries = 5
```

To use another built-in backend, change `name`:

```toml
[backend]
name = "codex"
```

For a custom backend, define the command and point `name` at it:

```toml
[backend]
name = "my-agent"

[backend.custom.my-agent]
command = "my-agent-cli"
invariant_args = ["run", "--no-interactive"]
```

Loop files can override the backend model or parameters per step.

## Common Commands

```bash
smithers init
smithers run --loop simple --feature my-feature --prompt "Describe the task"
smithers run --feature my-feature --resume
smithers --help
```

## Exit Codes

| Code | Meaning |
|------|---------|
| 0 | Workflow completed successfully |
| 1 | Validation failed |
| 2 | Loop aborted because of max iterations, retries, or a missing transition |
| 3 | Other runtime error |

## Development

To work on Smithers itself:

```bash
cargo build
cargo test
cargo clippy
cargo fmt --check
```

For product and architecture notes, see `docs/`.

## License

MIT. See [LICENSE](LICENSE).
