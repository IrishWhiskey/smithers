# Smithers — Product Requirements Document

## Overview

Smithers is a lightweight, Rust-based orchestrator that runs AI agent CLIs in structured loops.

Existing orchestrators — such as [ralph-orchestrator](https://github.com/mikeyobrien/ralph-orchestrator), [loopgpt](https://github.com/farizrahman4u/loopgpt), and [agent-loop](https://github.com/ngaut/agent-loop) — pioneered the idea of putting AI agents into iterative dev loops. However, they tend to share a common trajectory: starting simple, then accumulating integrations and abstractions (web dashboards, chat bots, event systems, plugin frameworks) before the core loop is truly reliable. Smithers takes a different approach.

### North Star

**Simple and robust first.** Smithers does one thing well: run a reliable state-machine loop over agent CLIs with deterministic hooks. No extra integrations, no abstractions beyond what the core loop requires. Higher-level features are added only after the foundation is battle-tested.

### Design Principles

- **Separation of concerns**: agent definitions (what to do) are decoupled from loop definitions (how to orchestrate), making agents reusable across workflows
- **Fail fast**: validate the entire state machine before invoking any backend — no surprises mid-run
- **Predictable behavior**: no implicit side effects, no magic. Smithers does exactly what the config says
- **Minimal surface area**: ship the core loop, nothing else. Integrations come after the foundation is solid
- **Clear file conventions**: checked-in config vs. gitignored working state, with a well-defined directory structure

---

## Core Concepts

Smithers has four core concepts:

| Concept     | What it is                                   | Format        | Location                |
|-------------|----------------------------------------------|---------------|-------------------------|
| **Agent**   | A reusable prompt definition with declared output signals | Markdown + YAML frontmatter | `.smithers/agents/`     |
| **Loop**    | A state machine wiring agents and hooks into a workflow   | TOML          | `.smithers/loops/`      |
| **Hook**    | A deterministic script that participates in the loop as a first-class step | Shell script  | `.smithers/hooks/`      |
| **Backend** | An AI agent CLI that Smithers invokes (e.g., Claude Code) | Configured    | `.smithers/config.toml` |

---

## Architecture

### State Machine Model

A loop is a **state machine**. Each state is a **step**, and each step is either:

- **Agent step**: invokes an AI agent CLI with a prompt, parses the output for a signal
- **Hook step**: runs a deterministic script, produces a signal based on exit code

Both step types produce output signals and participate in transitions equally. Transitions are defined in the loop TOML file and map output signals to the next step.

### Execution Flow

```
smithers run --loop tdd --feature add-auth
         |
         v
  [Pre-run validation]  -- fail fast if anything is misconfigured
         |
         v
  [Enter state machine at "entry" step]
         |
         v
  [Run step] --> agent step: invoke backend CLI with prompt
         |       hook step: run script
         v
  [Parse output signal]
         |
         +--> signal matches LOOP_COMPLETE --> stop
         |
         +--> signal matches a transition --> go to next step
         |
         +--> signal is invalid --> retry with error context (up to max_retries)
         |
         +--> max_retries exceeded --> abort
```

### Completion

An agent signals completion by emitting `LOOP_COMPLETE` in its output. This is a universal signal that stops the loop regardless of which step emitted it.

Magic strings are used for v1 (universally compatible with agent CLIs). A more deterministic mechanism (e.g., exit codes) may replace this in a future version.

### Failure Handling

When a step fails (invalid output, hook failure, backend crash):

1. Smithers retries the step with the failure context injected into the prompt
2. The injected message tells the agent what went wrong (e.g., "Invalid output. Valid outputs are: PASS, FAIL")
3. Retries are bounded by `max_retries` per step
4. If `max_retries` is exceeded, the loop aborts

### Safety Rails

- **Max iterations** (global): hard cap on total steps executed across the entire loop run
- **Max retries** (global default, overridable per step): prevents any single step from looping forever — a common failure mode in existing orchestrators. Defaults to 5 if not specified in `config.toml`

---

## Agent File Format

Agent files are Markdown with YAML frontmatter. The frontmatter is the machine-parseable zone; everything below it is the prompt.

### Specification

```markdown
---
name: <string>           # Unique identifier, referenced by loop TOML
description: <string>    # Human-readable description
outputs:                 # Map of signal -> description (when to emit it)
  SIGNAL_NAME: <string>  # Each entry is a valid output signal
---

<prompt body — sent to the agent CLI as instructions>
```

### Example

```markdown
---
name: reviewer
description: Reviews code changes for correctness and quality
outputs:
  PASS: The code meets all quality criteria and is ready to proceed.
  FAIL: Changes are needed. Explain what must be fixed.
---

# Instructions

You are a code reviewer. Review the changes made in the current working directory.

Evaluate:
- Correctness of the implementation
- Adequate test coverage
- Edge case handling
- Code clarity and maintainability

Provide detailed feedback on any issues found.
```

### Prompt Assembly

When Smithers invokes an agent step, the engine assembles a prompt from these parts (in order):

1. **Context preamble** — machine-generated framing identifying the agent, the step name, and the incoming signal (if any)
2. **Agent prompt body** — everything below the frontmatter in the `.md` file (the system prompt)
3. **Task prompt** — the user's `--prompt` text under a `## Task` header
4. **Handoff section** — tells the agent the feature directory path and instructs it to read `handoff.md` for context from the prior step and write a brief summary to `handoff.md` before signaling
5. **Output signal definitions** — auto-appended from the frontmatter so the agent knows what signals it can emit

Smithers auto-appends the output signal definitions from the frontmatter to the prompt. This makes the frontmatter the single source of truth for outputs — no duplication between the parseable section and the instructions.

Inter-step context is file-based: each agent writes a short summary to `handoff.md` in the feature directory, and the next agent reads it. Raw stdout is never forwarded between steps. The filesystem is implicitly shared — agents can read and write project files as needed.

---

## Loop File Format

Loop files are TOML. They define the state machine: which steps exist, what type each is, and how output signals map to transitions.

### Specification

```toml
name = "<string>"             # Loop name
entry = "<step_name>"         # First step to execute
max_iterations = <integer>    # Global hard cap on total steps executed
# description = "<string>"   # Optional human-readable description (not parsed by engine)

[steps.<step_name>]
agent = "<path>"              # Path to agent .md file (relative to .smithers/)
backend = "<string>"          # Backend to use (optional, falls back to config.toml default)
max_retries = <integer>       # Max retries for this step

[steps.<step_name>.transitions]
<OUTPUT_SIGNAL> = "<next_step_name | LOOP_COMPLETE>"

[steps.<step_name>]           # Hook step variant
hook = "<path>"               # Path to hook script
[steps.<step_name>.transitions]
<OUTPUT_SIGNAL> = "<next_step_name | LOOP_COMPLETE>"
```

For hook steps, output signals are derived from exit codes:
- Exit code 0 maps to the first transition key (conventionally `pass`)
- Non-zero exit code maps to the second transition key (conventionally `fail`)

### Example: TDD Workflow

```toml
name = "tdd-workflow"
entry = "planner"
max_iterations = 15

[steps.planner]
agent = "agents/planner.md"
backend = "claude"
max_retries = 3

[steps.planner.transitions]
complete = "developer"

[steps.developer]
agent = "agents/developer.md"
backend = "claude"
max_retries = 5

[steps.developer.transitions]
complete = "run-tests"

[steps.run-tests]
hook = "hooks/test.sh"

[steps.run-tests.transitions]
pass = "reviewer"
fail = "developer"

[steps.reviewer]
agent = "agents/code_reviewer.md"
backend = "claude"
max_retries = 3

[steps.reviewer.transitions]
pass = "LOOP_COMPLETE"
fail = "developer"
```

This defines the flow: planner -> developer -> run-tests -> reviewer, with the test hook bouncing back to the developer on failure, and the reviewer either approving (completing the loop) or sending back to the developer.

---

## Project Structure

Smithers uses a `.smithers/` directory at the project root, similar to how `.git/` works.

```
.smithers/
  config.toml              # Global defaults (default backend, max_retries, etc.)
  agents/                  # Agent definition files (checked in)
    planner.md
    developer.md
    code_reviewer.md
  loops/                   # Loop/workflow definitions (checked in)
    tdd.toml
    review.toml
  hooks/                   # Hook scripts (checked in)
    test.sh
    lint.sh
  features/                # Working area (GITIGNORED)
    add-auth/
      checkpoint.toml      # Smithers-managed checkpoint for resume
      plan.md              # Agent-written working files
      notes.md
    fix-parsing-bug/
      checkpoint.toml
      investigation.md
  .gitignore               # Contains: features/
```

### What Gets Checked In

- `config.toml`, `agents/`, `loops/`, `hooks/` — these are the reusable building blocks of your workflows
- `.gitignore` — ensures `features/` is never committed

### What Gets Gitignored

- `features/` — ephemeral working area for agent output, organized by feature name
- Each feature gets its own subdirectory to avoid collisions
- Agents are instructed to write temporary/working files to `.smithers/features/<feature-name>/`

---

## CLI Interface

### Commands

```
smithers init                                                       # Scaffold .smithers/
smithers run --loop <name> --feature <name> --prompt "<task>"       # Run a loop
smithers run --resume --feature <name>                              # Resume from checkpoint
```

### `smithers init`

Creates the `.smithers/` directory with:
- `config.toml` with sensible defaults
- Five agents (designer, design reviewer, developer, code reviewer, documenter)
- A `simple` loop wiring them into a design-implement-review workflow
- `.gitignore` for `features/`

### `smithers run`

Runs a loop. Required flags:
- `--loop <name>`: which loop definition to use (looks in `.smithers/loops/<name>.toml`)
- `--feature <name>`: feature name, determines the working subdirectory in `.smithers/features/`
- `--prompt <text>`: the task description — what needs to be done

Both `--loop` and `--prompt` are optional when `--resume` is set (inferred from checkpoint).

Optional flags:
- `--resume`: resume from the last checkpoint instead of starting fresh

### Output

For v1, Smithers streams backend output to the terminal in real-time. The user sees exactly what the agent CLI produces, as if running it directly.

---

## Pre-run Validation

Smithers validates everything before invoking any backend. Errors are emitted as early as possible.

Checks performed at `smithers run` time:

1. **Config exists**: `.smithers/config.toml` is present and parseable
2. **Loop exists**: the specified loop TOML file exists and parses correctly
3. **Entry step exists**: the `entry` step is defined in the loop
4. **Agent files parse**: all referenced agent `.md` files exist, have valid frontmatter, and define at least one output
5. **Transitions are valid**: every transition in the loop references an output signal that exists in the corresponding agent's frontmatter
6. **Hook scripts exist**: all referenced hook scripts exist and are executable
7. **No dangling transitions**: every transition target is either `LOOP_COMPLETE` or a step defined in the loop
8. **Unreachable steps**: warn if any defined steps are never referenced as a transition target (and aren't the entry step)
9. **Backend available**: the backend CLI (e.g., `claude`) is installed and accessible in PATH

If any check fails, Smithers prints a clear error message and exits before invoking anything.

---

## Persistence and Resume

### Checkpoints

After each step completes, Smithers writes a checkpoint to `.smithers/features/<feature-name>/checkpoint.toml`:

```toml
loop = "tdd"
current_step = "run-tests"
last_signal = "pass"
iteration = 7
prompt = "Add OAuth login"
```

The checkpoint stores the signal and current position so `--resume` can pick up where it left off. It also stores the task prompt so `--resume` can continue without re-specifying `--prompt`.

This allows resuming a run from where it left off with `smithers run --resume --feature <name>`.

### Independence

Each run is independent by default. Smithers does not maintain cross-run state, history, or memories. The checkpoint file is the only persistence mechanism, and it's overwritten on each new run (unless `--resume` is used).

---

## Error Handling

| Scenario | Behavior |
|----------|----------|
| Agent emits invalid output signal | Retry with error context injected into prompt. Up to `max_retries`, then abort. |
| Hook script exits non-zero | Follow the `fail` transition as defined in the loop TOML. |
| Backend CLI crashes | Treat as a failed iteration. Retry up to `max_retries`, then abort. |
| Max iterations reached | Abort the loop with a clear message indicating the global limit was hit. |
| Max retries reached on a step | Abort the loop with a clear message indicating which step exhausted retries. |
| Pre-run validation fails | Print error(s) and exit before invoking any backend. |

---

## Backends

### Supported Backends

Smithers supports multiple AI agent CLIs as backends. Each backend implements a common Rust trait, making the engine backend-agnostic. **v1 ships with Claude Code only**; the remaining backends are designed here and will be implemented post-v1.

| Backend | CLI Command | Notes |
|---------|-------------|-------|
| **Claude Code** | `claude` | `--print` mode, stdin prompt delivery |
| **Codex** | `codex` | OpenAI's coding agent CLI |
| **Cursor CLI** | `cursor` | Cursor's agent CLI |
| **Charm's Crush** | `crush` | Charm's AI coding agent |
| **Mistral Vbe** | `mistral` | Mistral's agent CLI |
| **Aider** | `aider` | LLM-powered coding assistant |
| **Goose** | `goose` | AI coding agent by Block |
| **OpenHands** | `openhands` | Open-source coding agent (formerly OpenDevin) |
| **ForgeCode** | `forgecode` | AI coding agent with ACP support |
| **Opencode** | `opencode` | Terminal-based AI coding tool |
| **Oh-my-pi** | `oh-my-pi` | Raspberry Pi-focused AI assistant |
| **Pi** | `pi` | AI assistant CLI |
| **Antigravity ACP** | `antigravity` | ACP-native agent |

### Output Formats

Backends produce output in one of three formats. Smithers negotiates the best available format automatically, preferring higher-fidelity formats:

| Priority | Format | Description |
|----------|--------|-------------|
| 1 (best) | **ACP** | Agent Communication Protocol — structured JSON with metadata (cost, tokens, timing) |
| 2 | **JSON** | Structured JSON output |
| 3 (fallback) | **TEXT** | Plain text with last-match signal parsing |

By default, Smithers uses the highest-fidelity format the backend supports. A backend can be explicitly configured to "downgrade" to a lower-fidelity format via the `output_format` field in config.

### Streaming

Backend output is streamed to the terminal in real-time by default. This can be disabled per-backend via the `streaming = false` toggle, causing Smithers to buffer the full output before displaying it.

### Configuration

Global default in `.smithers/config.toml`:

```toml
[backend]
name = "claude"
model = "opus"               # optional global default model

[backend.params]
effort = "high"              # backend-specific key-value pairs

# Global default for agent step retries (overridable per-step in loop TOML)
max_retries = 5

# Only needed for custom (non-built-in) backends:
# [backend.custom.my-tool]
# command = "./my-wrapper.sh"
# invariant_args = ["--batch"]
```

Known backends (e.g., `"claude"`) have their command and invariant args baked into code — users only configure `name`, `model`, and `params`. Custom backends are defined under `[backend.custom.<name>]`.

Per-step overrides are supported in loop TOML files via the `backend` field on each step, supporting both a string form (`backend = "codex"`) and a table form with `model` and `params` overrides.

### Prompt Skills

Engine-level prompt skills live on dedicated typed fields of the `[backend]` table (and per-step backend overrides), separate from the pass-through `[backend.params]` map. The only such skill today is **caveman**: setting `caveman = "<level>"` injects a response-style compression preamble before the output-signal definitions, reducing output tokens while leaving signals, code blocks, and error messages untouched. Supported levels are `lite`, `full`, `ultra`, `wenyan-lite`, `wenyan-full`, `wenyan-ultra`, plus the sentinel `off` (used per-step to disable a global default). Validation rejects any other value before the engine runs. Because `caveman` is its own field, `[backend.params]` remains a pure pass-through namespace — custom backends can still use a `caveman` CLI flag without collision. See `docs/design/backend.md` and `docs/design/prompt-assembly.md` for details.

### Adding New Backends

The backend interface is a Rust trait. Adding a new backend is a matter of implementing the trait in a new file within `src/backend/` and registering it in the backend factory — no changes to core loop logic required.

---

## v1 Scope

### In Scope

- State machine loop engine with agent and hook steps
- Agent file format (Markdown + YAML frontmatter)
- Loop file format (TOML)
- Claude Code backend (additional backends designed but not shipped in v1)
- Output format negotiation (ACP > JSON > TEXT) with per-backend downgrade toggle
- Per-backend streaming toggle
- Pre-run validation
- Real-time output streaming
- Checkpoint and resume
- `smithers init` scaffolding
- `cargo install` distribution
- Single crate: `lib.rs` (public API) + `main.rs` (CLI)

### Non-goals (Explicitly Out for v1)

- Web UI or dashboard
- Telegram or chat integrations
- MCP server mode
- Pub/sub event system
- Memory or knowledge persistence across runs
- Task tracking system
- Concurrency control or lock files (users use git worktrees)
- Multiple backend implementations beyond Claude Code (designed but post-v1)
- Config profiles
- TUI or structured status display
- Plugin or extension system

---

## Future Considerations

These are ideas that may be explored after v1 is stable:

- **Deterministic completion signaling**: replace magic strings with exit codes for TEXT-format backends
- **Additional backend implementations**: Codex, Cursor CLI, Charm's Crush, Mistral Vbe, Aider, Goose, ForgeCode, OpenHands, Opencode, Oh-my-pi, Pi, Antigravity ACP (trait is designed, implementations are post-v1)
- **Prebuilt binaries**: GitHub Releases alongside `cargo install`
- **Workspace split**: if the binary accumulates heavy dependencies, split into lib + CLI crates
- **Configurable verbosity**: `--quiet` and `--verbose` flags for output control
- **`smithers validate` command**: standalone validation without running
- **Cost tracking**: parse backend output for token/cost data, enforce spend limits
- **Stuck loop detection**: detect repeated identical outputs across iterations
