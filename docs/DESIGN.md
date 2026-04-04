# Smithers — Design Document

## 1. Goals

Deliver a single Rust binary (`smithers`) that runs AI agent CLIs in a validated, deterministic state-machine loop. The design optimizes for:

- **Correctness before execution** — the entire workflow is validated before any backend is invoked
- **Transparency** — output streams directly to the terminal; no hidden state or implicit behavior
- **Simplicity** — one crate, minimal dependencies, no abstractions beyond what the state machine requires

This document covers the internal architecture, data models, module layout, key algorithms, and trade-offs for the v1 implementation described in the PRD.

---

## 2. Crate Structure

Single crate, dual target — a library (`lib.rs`) and a binary (`main.rs`).

```
smithers/
  Cargo.toml
  src/
    main.rs           # CLI entry point
    lib.rs            # Public API re-exports
    config.rs         # config.toml parsing
    agent.rs          # Agent .md file parsing
    workflow.rs       # Loop .toml file parsing
    engine.rs         # State machine executor
    backend.rs        # Backend trait + Claude Code impl
    validation.rs     # Pre-run validation
    checkpoint.rs     # Checkpoint read/write
    init.rs           # `smithers init` scaffolding
    error.rs          # Error types
```

The module is named `workflow.rs` (not `loop.rs`) because `loop` is a Rust keyword.

### Why a single crate

The PRD explicitly scopes v1 to a single crate. A workspace split is listed as a future consideration if heavy dependencies accumulate. For now, one crate keeps the build simple and avoids premature abstraction of the public API boundary.

---

## 3. Dependencies

| Crate | Purpose |
|-------|---------|
| `clap` (derive) | CLI argument parsing |
| `serde` + `serde_derive` | Serialization/deserialization for all config types |
| `toml` | Parsing loop files, config, and checkpoints |
| `serde_yaml` | Parsing YAML frontmatter in agent `.md` files |
| `thiserror` | Ergonomic error type definitions |
| `tokio` (rt, process, io) | Async child process spawning and output streaming |
| `indexmap` | Preserving insertion order for hook exit-code-to-signal mapping |

No web frameworks, no TUI libraries, no database drivers.

---

## 4. Data Models

### 4.1 Config

Parsed from `.smithers/config.toml`.

```rust
#[derive(Deserialize)]
struct Config {
    backend: BackendConfig,
}

#[derive(Deserialize)]
struct BackendConfig {
    default: String,
    #[serde(flatten)]
    backends: HashMap<String, BackendDef>,
}

#[derive(Deserialize)]
struct BackendDef {
    command: String,
    args: Vec<String>,
}
```

The `#[serde(flatten)]` on `backends` allows the TOML to use `[backend.claude]` sections naturally, while the `default` field lives at the `[backend]` level.

### 4.2 Agent

Parsed from `.smithers/agents/<name>.md`.

```rust
struct Agent {
    name: String,
    description: String,
    outputs: IndexMap<String, String>,  // signal name -> description
    prompt_body: String,                // everything below the frontmatter
}
```

`outputs` uses `IndexMap` to preserve declaration order. This matters for hook exit-code mapping (see Section 8) and for deterministic prompt assembly.

### 4.3 Workflow (Loop)

Parsed from `.smithers/loops/<name>.toml`.

```rust
#[derive(Deserialize)]
struct Workflow {
    name: String,
    entry: String,
    max_iterations: u32,
    steps: HashMap<String, Step>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Step {
    Agent(AgentStep),
    Hook(HookStep),
}

#[derive(Deserialize)]
struct AgentStep {
    agent: PathBuf,
    backend: Option<String>,
    max_retries: u32,
    transitions: HashMap<String, String>,
}

#[derive(Deserialize)]
struct HookStep {
    hook: PathBuf,
    transitions: IndexMap<String, String>,
}
```

The `Step` enum uses `#[serde(untagged)]` — serde distinguishes the variants by the presence of the `agent` or `hook` key. `HookStep.transitions` uses `IndexMap` because exit-code-to-signal mapping depends on declaration order.

### 4.4 Checkpoint

Written to and read from `.smithers/features/<feature>/checkpoint.toml`.

```rust
#[derive(Serialize, Deserialize)]
struct Checkpoint {
    loop_name: String,       // which loop was running
    current_step: String,    // step that just completed
    last_signal: String,     // the signal that step produced
    iteration: u32,          // total steps executed so far
}
```

---

## 5. Backend Trait

```rust
trait Backend {
    /// Invoke the backend with the given prompt.
    /// Streams raw output to stdout in real-time.
    /// Returns the full captured output for signal parsing.
    async fn invoke(&self, prompt: &str) -> Result<String, BackendError>;
}
```

### 5.1 Claude Code Implementation

```rust
struct ClaudeCodeBackend {
    command: String,    // e.g. "claude"
    args: Vec<String>,  // e.g. ["--print"]
}
```

`invoke()` does the following:

1. Spawn the process via `tokio::process::Command` with the prompt passed on **stdin** (piped)
2. Stream stdout line-by-line: write each line to the terminal **and** append to an internal buffer
3. Wait for the process to exit
4. On non-zero exit code, return `BackendError::ProcessFailed`
5. On success, return the full buffered output

#### Prompt delivery

The prompt is written to the child process's stdin (piped), then stdin is closed. This avoids shell escaping issues that arise from passing prompts as command-line arguments and removes length limits imposed by `ARG_MAX`.

#### Output streaming (tee)

The child process's stdout is set to `Stdio::piped()`. A read loop consumes stdout line-by-line, printing each line to the real terminal (`io::stdout`) and appending to a `String` buffer. When the child exits, the buffer is returned for signal parsing.

```
  smithers process
  ┌──────────────────────────────┐
  │  spawn claude --print        │
  │       stdin  <── prompt      │
  │       stdout ──┬──> terminal │  (real-time)
  │                └──> buffer   │  (for signal parsing)
  └──────────────────────────────┘
```

Stderr from the backend is inherited (passed through to the terminal) so that the user sees backend diagnostics.

---

## 6. Engine (State Machine Executor)

The engine is the core of Smithers. It is a sequential loop — no concurrency within a run.

### 6.1 Execution Algorithm

```
fn run(workflow, config, feature, resume) -> Result<()>:
    agents = load all agent files referenced by workflow
    backend_pool = resolve backends for each agent step

    if resume:
        checkpoint = load checkpoint from features/<feature>/
        step = resolve next step from checkpoint.last_signal
        iteration = checkpoint.iteration
    else:
        step = workflow.entry
        iteration = 0

    last_output = None

    while iteration < workflow.max_iterations:
        iteration += 1
        retries = 0

        loop:  // retry loop
            signal = match step.type:
                Agent => run_agent_step(step, agents, last_output, backend_pool)
                Hook  => run_hook_step(step, last_output)

            match signal:
                Ok(sig) =>
                    write_checkpoint(feature, workflow, step, sig, iteration)
                    last_output = captured output
                    break
                Err(InvalidSignal) if retries < step.max_retries =>
                    retries += 1
                    inject error context into prompt, retry
                Err(e) =>
                    return Err(abort with context)

        next = step.transitions[signal]
        if next == "LOOP_COMPLETE":
            return Ok(())
        step = workflow.steps[next]

    return Err(MaxIterationsExceeded)
```

### 6.2 Agent Step Execution

1. **Assemble the prompt**:
   - Start with the agent's `prompt_body`
   - If `last_output` is present, append it under a `## Previous Step Output` header
   - Append the output signal definitions from frontmatter (auto-generated section)
   - If this is a retry, append the retry context (what went wrong)
2. **Invoke the backend** via the `Backend` trait
3. **Parse the signal** from the captured output (see Section 7)
4. Return the signal and captured output

#### Auto-appended signal section

The engine generates this block and appends it to every agent prompt:

```
## Output Signals

You MUST end your response with exactly one of the following signals on its own line:

- PASS: The code meets all quality criteria and is ready to proceed.
- FAIL: Changes are needed. Explain what must be fixed.
```

This is generated from `Agent.outputs` and is the only way signals are communicated to the agent. Prompt authors never duplicate this information.

### 6.3 Hook Step Execution

1. Spawn the hook script as a child process via `tokio::process::Command`
2. If `last_output` is present, pipe it to the hook's **stdin**
3. Stream stdout/stderr to the terminal (same tee approach as backends)
4. Wait for exit
5. Map exit code to signal:
   - Exit 0 → first key in `transitions` (by insertion order)
   - Non-zero → second key in `transitions`
6. Return the signal and captured stdout

Hooks do not have a retry mechanism — they are deterministic. If a hook fails, it follows the `fail` transition. If it has no matching transition, the loop aborts.

### 6.4 `last_output` Propagation

The output of each step (the full captured stdout) is carried forward as `last_output` and made available to the next step. For agent steps, it is injected into the prompt. For hook steps, it is piped to stdin. This creates a natural data pipeline through the state machine without requiring shared memory or files.

---

## 7. Signal Parsing

Signal parsing extracts a declared output signal from the raw backend output.

### Algorithm

```
fn parse_signal(output: &str, valid_signals: &[&str]) -> Result<String, InvalidSignal>:
    // Scan lines in reverse (last match wins)
    for line in output.lines().rev():
        trimmed = line.trim()
        for signal in valid_signals:
            if trimmed == signal:
                return Ok(signal)

    return Err(InvalidSignal { valid: valid_signals })
```

### Design Decision: Last-Match Strategy

Agents frequently reason about signals before producing a final answer. For example, a reviewer might write "I considered emitting PASS, but there are issues" before concluding with FAIL. Scanning from the bottom avoids false positives from reasoning text.

The signal must appear on its own line (after trimming whitespace). This prevents partial matches within prose.

### Retry Prompt Injection

When signal parsing fails, the retry prompt appends:

```
## Retry Required

Your previous response did not contain a valid output signal.
You MUST end your response with exactly one of the following signals on its own line:

- PASS
- FAIL

Do not include any text after the signal line.
```

This is explicit and directive — it tells the agent exactly what went wrong and what to do differently.

---

## 8. Hook Exit Code Mapping

The PRD specifies that exit code 0 maps to the first transition key and non-zero maps to the second. This relies on insertion order of TOML keys.

### Implementation

`HookStep.transitions` is deserialized into an `IndexMap<String, String>`, which preserves TOML key order. The mapping is:

```rust
fn signal_from_exit_code(code: i32, transitions: &IndexMap<String, String>) -> Result<String> {
    let keys: Vec<&String> = transitions.keys().collect();
    match (code, keys.len()) {
        (0, n) if n >= 1 => Ok(keys[0].clone()),
        (_, n) if n >= 2 => Ok(keys[1].clone()),
        _ => Err(HookError::InsufficientTransitions),
    }
}
```

**Convention**: hook transitions should be declared as `pass` first, `fail` second. Validation (Section 9) will warn if a hook step has fewer than two transitions.

---

## 9. Pre-run Validation

Validation runs as a distinct phase before the engine starts. It collects all errors and reports them together rather than failing on the first one.

### Validation Checks

| # | Check | Severity |
|---|-------|----------|
| 1 | `config.toml` exists and parses | Error |
| 2 | Loop TOML file exists and parses | Error |
| 3 | `entry` step exists in the loop | Error |
| 4 | All agent `.md` files exist and parse (valid frontmatter, at least one output) | Error |
| 5 | All hook scripts exist and are executable (`+x`) | Error |
| 6 | Every agent step transition key matches a declared output in the agent's frontmatter | Error |
| 7 | Every transition target is either `LOOP_COMPLETE` or a step defined in the loop | Error |
| 8 | Default backend is defined in config | Error |
| 9 | Backend CLI is found in `PATH` | Error |
| 10 | Hook steps have at least 2 transitions | Warning |
| 11 | Steps unreachable from `entry` (not a transition target and not `entry`) | Warning |

### Implementation

```rust
struct ValidationResult {
    errors: Vec<ValidationError>,
    warnings: Vec<ValidationWarning>,
}

fn validate(config: &Config, workflow: &Workflow, smithers_dir: &Path) -> ValidationResult
```

Errors are fatal — `smithers run` exits non-zero. Warnings are printed but execution proceeds.

### Graph Reachability (Check #11)

Build an adjacency set from all transitions. Walk from `entry`, collecting visited steps. Any step not visited is unreachable. This is a simple BFS/DFS — no need for a graph library.

---

## 10. Checkpoint and Resume

### Write Path

After each step completes successfully, the engine writes `checkpoint.toml`:

```rust
fn write_checkpoint(feature_dir: &Path, checkpoint: &Checkpoint) -> Result<()> {
    let content = toml::to_string(checkpoint)?;
    let path = feature_dir.join("checkpoint.toml");
    fs::write(&path, content)?;
    Ok(())
}
```

The write is atomic-ish: write to a temp file in the same directory, then rename. This prevents a partially written checkpoint if the process is killed mid-write.

### Read Path (Resume)

When `--resume` is used:

1. Load `checkpoint.toml` from `.smithers/features/<feature>/`
2. Validate that `checkpoint.loop_name` matches the `--loop` argument (if provided)
3. Resolve the next step by looking up `checkpoint.last_signal` in the transitions of `checkpoint.current_step`
4. Set `iteration = checkpoint.iteration`
5. Enter the engine loop at the resolved next step

If the checkpoint indicates the last step produced a signal that maps to `LOOP_COMPLETE`, the run exits immediately — it was already finished.

### Fresh Run

Without `--resume`, any existing checkpoint for the feature is overwritten from step one. The `features/<feature>/` directory is created if it doesn't exist but is **not** cleared — agents may have written working files the user wants to keep.

---

## 11. CLI Design

Built with `clap` derive macros.

```rust
#[derive(Parser)]
#[command(name = "smithers")]
enum Cli {
    /// Scaffold a new .smithers/ directory with examples
    Init,
    /// Run a workflow loop
    Run {
        /// Loop definition name (looks in .smithers/loops/<name>.toml)
        #[arg(long)]
        loop_name: String,
        /// Feature name (working directory: .smithers/features/<name>/)
        #[arg(long)]
        feature: String,
        /// Resume from last checkpoint
        #[arg(long, default_value_t = false)]
        resume: bool,
    },
}
```

Note: the field is `loop_name` internally but the CLI flag is `--loop` (configured via `#[arg(long = "loop")]`).

### `smithers init`

Creates the `.smithers/` directory tree with:
- `config.toml` — default backend pointing to `claude`
- `agents/` — one example agent file
- `loops/` — one example loop file
- `hooks/` — one example hook script (marked executable)
- `.gitignore` — containing `features/`

If `.smithers/` already exists, exit with an error — don't silently overwrite.

### Exit Codes

| Code | Meaning |
|------|---------|
| 0 | Loop completed successfully (`LOOP_COMPLETE` reached) |
| 1 | Pre-run validation failed |
| 2 | Loop aborted (max iterations or max retries exceeded) |
| 3 | Runtime error (backend crash, I/O failure, etc.) |

Distinct exit codes let callers (scripts, CI) handle each case differently.

---

## 12. Agent File Parsing

Agent `.md` files use YAML frontmatter delimited by `---` lines.

### Parsing Algorithm

1. Read the file as a UTF-8 string
2. Assert the file starts with `---\n`
3. Find the second `---\n` delimiter
4. Extract the YAML between delimiters, deserialize into the frontmatter struct
5. Everything after the second delimiter is `prompt_body` (trimmed of leading whitespace)

```rust
fn parse_agent(content: &str) -> Result<Agent, AgentParseError> {
    let content = content.trim_start();
    if !content.starts_with("---") {
        return Err(AgentParseError::MissingFrontmatter);
    }
    let after_first = &content[3..].trim_start_matches('\n');
    let end = after_first.find("\n---")
        .ok_or(AgentParseError::MissingFrontmatter)?;
    let yaml = &after_first[..end];
    let frontmatter: AgentFrontmatter = serde_yaml::from_str(yaml)?;
    let body = after_first[end + 4..].trim_start().to_string();
    // ...
}
```

No external markdown-frontmatter crate is needed — the format is simple enough to parse directly, and it avoids pulling in a markdown parser as a dependency.

---

## 13. Error Types

```rust
#[derive(thiserror::Error, Debug)]
enum SmithersError {
    #[error("configuration error: {0}")]
    Config(#[from] ConfigError),

    #[error("validation failed:\n{0}")]
    Validation(ValidationResult),

    #[error("agent parse error in {path}: {source}")]
    AgentParse { path: PathBuf, source: AgentParseError },

    #[error("workflow parse error in {path}: {source}")]
    WorkflowParse { path: PathBuf, source: toml::de::Error },

    #[error("step '{step}' exhausted retries ({retries}/{max_retries})")]
    MaxRetries { step: String, retries: u32, max_retries: u32 },

    #[error("loop hit max iterations ({max})")]
    MaxIterations { max: u32 },

    #[error("backend error: {0}")]
    Backend(#[from] BackendError),

    #[error("checkpoint error: {0}")]
    Checkpoint(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}
```

All errors carry enough context to produce actionable messages. The user should be able to fix the problem from the error alone.

---

## 14. Prompt Assembly (Full Picture)

This section shows the complete prompt that an agent backend receives, assembled from its parts.

```
┌─────────────────────────────────────────────────┐
│  Agent prompt body (from .md file)              │
│                                                 │
│  # Instructions                                 │
│  You are a code reviewer. Review the changes... │
├─────────────────────────────────────────────────┤
│  ## Previous Step Output               (if any) │
│                                                 │
│  <raw stdout from the previous step>            │
├─────────────────────────────────────────────────┤
│  ## Output Signals                              │
│                                                 │
│  You MUST end your response with exactly one    │
│  of the following signals on its own line:      │
│                                                 │
│  - PASS: The code meets all quality criteria... │
│  - FAIL: Changes are needed...                  │
├─────────────────────────────────────────────────┤
│  ## Retry Required              (only on retry) │
│                                                 │
│  Your previous response did not contain a       │
│  valid output signal...                         │
└─────────────────────────────────────────────────┘
```

The engine owns prompt assembly. Agents are never responsible for knowing how to format their own signal output — the engine injects that knowledge.

---

## 15. `smithers init` Scaffold

The `init` command writes a complete, runnable example so the user can `smithers run` immediately after init.

### Generated Files

**`.smithers/config.toml`**
```toml
[backend]
default = "claude"

[backend.claude]
command = "claude"
args = ["--print"]
```

**`.smithers/agents/example.md`**
```markdown
---
name: example
description: An example agent that greets the user
outputs:
  DONE: The greeting has been delivered.
---

# Instructions

Say hello and introduce yourself as a Smithers example agent.
```

**`.smithers/loops/example.toml`**
```toml
name = "example"
entry = "greet"
max_iterations = 5

[steps.greet]
agent = "agents/example.md"
max_retries = 2

[steps.greet.transitions]
DONE = "LOOP_COMPLETE"
```

**`.smithers/hooks/example.sh`**
```bash
#!/usr/bin/env bash
echo "Hook executed successfully"
exit 0
```

**`.smithers/.gitignore`**
```
features/
```

---

## 16. Testing Strategy

### Unit Tests

| Module | What's Tested |
|--------|---------------|
| `agent.rs` | Frontmatter parsing, missing fields, malformed YAML, prompt body extraction |
| `workflow.rs` | TOML parsing, step variant detection (agent vs hook), transition deserialization |
| `config.rs` | Config parsing, backend resolution, missing defaults |
| `validation.rs` | Each validation check in isolation using constructed test data |
| `engine.rs` | Signal parsing (last-match, no-match, exact-line-match) |
| `checkpoint.rs` | Round-trip serialize/deserialize, resume resolution |

### Integration Tests

Integration tests use a mock backend — a shell script that echoes predetermined output:

```bash
#!/usr/bin/env bash
# mock-backend.sh — reads stdin (prompt), emits a signal
cat > /dev/null  # consume stdin
echo "Thinking about it..."
echo "PASS"
```

This is configured as a backend in `config.toml`:

```toml
[backend.mock]
command = "bash"
args = ["mock-backend.sh"]
```

Integration tests exercise:
- A full loop run from entry to `LOOP_COMPLETE`
- Retry behavior with a backend that emits invalid output on the first call
- Max iterations abort
- Max retries abort
- Checkpoint write and resume
- Hook step execution and transition
- Validation rejection of invalid configs

### No Mocking the Filesystem

Tests use `tempdir` with real `.smithers/` directory structures. This keeps tests honest — they exercise the same file I/O paths as production.

---

## 17. Key Design Decisions and Trade-offs

### 17.1 Stdin for Prompt Delivery (not CLI args)

**Decision**: Pass the assembled prompt to the backend via stdin, not as a command-line argument.

**Why**: Prompts can be very large (multi-page agent instructions + previous step output). `ARG_MAX` on Linux is typically 2MB, but some systems are lower. Stdin has no practical limit and avoids shell escaping bugs.

**Trade-off**: Backends must read from stdin. Claude Code's `--print` flag reads from stdin by default, so this works. Future backends may need an adapter.

### 17.2 Last-Match Signal Parsing (not first-match)

**Decision**: Scan output lines in reverse; the last signal occurrence wins.

**Why**: Agents reason about signals in their output. A reviewer might write "I'm not sure if I should emit PASS" before concluding with FAIL. First-match would extract the wrong signal.

**Trade-off**: If an agent accidentally emits a signal in a trailing comment after its intended signal, the wrong one wins. This is unlikely in practice — agents are instructed to end with the signal.

### 17.3 Sequential Engine (no async concurrency in the loop)

**Decision**: Steps execute one at a time. No parallel step execution.

**Why**: The state machine is inherently sequential — each step's output feeds the next. Parallel execution would require fork/join semantics that the PRD explicitly excludes from v1.

**Trade-off**: Async (`tokio`) is still used for the backend invocation (streaming I/O from child processes). The engine loop itself is `async` but runs one step at a time.

### 17.4 IndexMap for Ordered Transitions

**Decision**: Use `IndexMap` instead of `HashMap` for hook transitions.

**Why**: Hook exit-code-to-signal mapping depends on the declaration order of transition keys in the TOML file. `HashMap` does not preserve insertion order.

**Trade-off**: Adds a dependency (`indexmap`). The alternative — requiring explicit exit-code-to-signal mapping in the TOML — would complicate the format for the common two-transition case.

### 17.5 No Feature Directory Cleanup

**Decision**: `smithers run` (without `--resume`) does not delete the `features/<name>/` directory before starting.

**Why**: Agents write working files (plans, notes, investigation docs) to the feature directory. Deleting these on a fresh run would destroy work the user might want to reference or that agents from the new run might benefit from.

**Trade-off**: Stale files from previous runs can accumulate. The user is expected to clean up manually if needed.

### 17.6 Atomic Checkpoint Writes

**Decision**: Write checkpoints via write-to-temp-then-rename.

**Why**: If Smithers is killed (Ctrl-C, OOM, power loss) mid-write, a partially written checkpoint would corrupt resume. Rename is atomic on POSIX filesystems.

**Trade-off**: Slightly more code than a direct `fs::write`. Worth it for correctness.

---

## 18. Execution Lifecycle (End-to-End)

```
$ smithers run --loop tdd --feature add-auth

1. Parse CLI args
2. Locate .smithers/ directory (walk up from cwd)
3. Load .smithers/config.toml
4. Load .smithers/loops/tdd.toml
5. Load all referenced agent .md files
6. Run pre-run validation (Section 9)
   ├── errors found → print all, exit 1
   └── clean (maybe warnings) → continue
7. Create .smithers/features/add-auth/ if needed
8. Enter engine loop at entry step
   ├── For each step:
   │   ├── Assemble prompt (Section 14)
   │   ├── Invoke backend / run hook
   │   ├── Parse signal (Section 7)
   │   ├── Write checkpoint (Section 10)
   │   └── Follow transition
   ├── On LOOP_COMPLETE → exit 0
   ├── On max_iterations → exit 2
   └── On max_retries exhausted → exit 2
```

### `.smithers/` Directory Discovery

Smithers looks for `.smithers/` starting from the current working directory and walking up parent directories (like `git` finds `.git/`). This allows running `smithers` from any subdirectory of a project.

---

## 19. Future Extension Points

These are not part of v1 but the design accommodates them without refactoring:

- **New backends**: Implement the `Backend` trait. The engine is backend-agnostic.
- **`smithers validate` command**: Call `validation::validate()` and exit. The validation module is already decoupled from the engine.
- **Structured signal output**: Change `parse_signal()` to look for JSON or exit codes instead of magic strings. The engine calls one function — swap the implementation.
- **Cost tracking**: Wrap the `Backend` trait in a decorator that parses token/cost data from output. The engine doesn't need to change.
- **Stuck loop detection**: Track the last N `(step, signal)` pairs in the engine loop. If they cycle, abort. Contained entirely within `engine.rs`.
