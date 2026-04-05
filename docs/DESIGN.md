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
  parse_signal.rs     # Signal parsing (last-match)
  prompt.rs           # Prompt assembly
  ...

src/backend/
  mod.rs              # Re-exports
  trait.rs            # Backend trait definition
  claude_code/        # Claude Code implementation
  ...

src/error/
  mod.rs              # Re-exports
  smithers.rs         # SmithersError enum
  backend.rs          # BackendError enum
  hook.rs             # HookError enum
  ...
```

Each `mod.rs` re-exports the public items from its sibling files so that external consumers use `crate::engine::run(...)` rather than `crate::engine::run::run(...)`.

The module is named `workflow/` (not `loop/`) because `loop` is a Rust keyword.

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
| `async-trait` | Object-safe async trait methods for `Backend` dynamic dispatch |

No web frameworks, no TUI libraries, no database drivers.

---

## 4. Data Models

### 4.1 Config

Parsed from `.smithers/config.toml`.

```rust
#[derive(Deserialize)]
struct Config {
    backend: BackendConfig,
    #[serde(default = "default_max_retries")]
    max_retries: u32,
}

fn default_max_retries() -> u32 { 5 }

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
    #[serde(default)]
    output_format: Option<OutputFormat>,
    #[serde(default = "default_streaming")]
    streaming: bool,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum OutputFormat {
    Acp,   // highest fidelity — structured JSON with metadata
    Json,  // structured JSON output
    Text,  // plain text with last-match signal parsing
}

fn default_streaming() -> bool { true }
```

`output_format` is `Option<OutputFormat>` — when `None`, the backend auto-negotiates by trying the highest-fidelity format the backend supports (ACP > JSON > TEXT). When explicitly set, it forces that format, acting as a "downgrade" toggle for backends that support a higher-fidelity mode but where the user prefers a simpler one.

`streaming` defaults to `true`. When set to `false`, Smithers buffers the full backend output before displaying it, rather than streaming line-by-line to the terminal. This is useful for backends that produce garbled output when streamed, or when the user prefers to see the complete response at once.

The `#[serde(flatten)]` on `backends` allows the TOML to use `[backend.claude]` sections naturally, while the `default` field lives at the `[backend]` level.

**Caveat**: Because `#[serde(flatten)]` merges all remaining keys into `backends`, a backend named `"default"` conflicts with the `default` field. In practice TOML rejects a key that is both a string and a table, so this would surface as a parse error rather than silent data loss. Validation still rejects `"default"` as a backend name (check #14) as a defensive measure with a clearer error message.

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

`outputs` uses `IndexMap` to preserve declaration order. This ensures deterministic prompt assembly — the auto-appended signal section (Section 6.2) always lists signals in the order the agent author declared them.

The `name` field is used for logging and error messages (e.g., "agent 'reviewer' emitted invalid signal"). It is not used for lookup — agents are referenced by file path in loop TOML. Agent names do not need to match their filenames, but should be unique within a workflow for clear diagnostics.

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
    max_retries: Option<u32>,
    transitions: HashMap<String, String>,
}

#[derive(Deserialize)]
struct HookStep {
    hook: PathBuf,
    transitions: IndexMap<String, String>,
}
```

`max_retries` is `Option<u32>` on the step — when omitted in the loop TOML, the engine falls back to `Config.max_retries` (which itself defaults to 5). This allows a global default in `config.toml` with per-step overrides in the loop TOML.

The `Step` enum uses `#[serde(untagged)]` — serde distinguishes the variants by the presence of the `agent` or `hook` key. `HookStep.transitions` uses `IndexMap` because exit-code-to-signal mapping depends on declaration order.

Agent and hook paths in step definitions (e.g., `agent = "agents/example.md"`, `hook = "hooks/test.sh"`) are resolved relative to the `.smithers/` directory.

**Caveat — untagged deserialization**: `#[serde(untagged)]` produces poor error messages on malformed input. When deserialization fails, serde reports the error from the *last* variant attempted (`HookStep`), not the one the user intended. A typo like `agnet = "..."` would produce an error about `hook` being missing. If this proves painful in practice, replace with a custom deserializer that inspects key presence directly.

**Caveat — unknown fields**: Neither `AgentStep` nor `HookStep` uses `#[serde(deny_unknown_fields)]`, so extra keys (e.g., `max_retries` on a hook step) are silently ignored. This is a deliberate trade-off: rejecting unknown fields is incompatible with `#[serde(untagged)]` (serde needs to try both variants without hard-failing on extra keys). Validation catches the important semantic errors instead (e.g., check #12 for hook transition count).

### 4.4 Checkpoint

Written to and read from `.smithers/features/<feature>/checkpoint.toml`.

```rust
#[derive(Serialize, Deserialize)]
struct Checkpoint {
    #[serde(rename = "loop")]
    loop_name: String,       // which loop was running
    current_step: String,    // step that just completed
    #[serde(rename = "last_output")]
    last_signal: String,     // the signal that step produced
    iteration: u32,          // total steps executed so far
}
```

The struct fields use Rust-friendly names (`loop_name`, `last_signal`) but serialize to the TOML keys defined in the PRD (`loop`, `last_output`) via `#[serde(rename)]`.

---

## 5. Backend Trait

```rust
#[async_trait]
trait Backend: Send + Sync {
    /// The output formats this backend supports, in order of preference.
    fn supported_formats(&self) -> &[OutputFormat];

    /// Invoke the backend with the given prompt.
    /// If streaming is enabled, streams raw output to stdout in real-time.
    /// Returns the full captured output for signal parsing.
    async fn invoke(&self, prompt: &str, format: OutputFormat, streaming: bool) -> Result<String, BackendError>;
}
```

The engine needs dynamic dispatch (`Box<dyn Backend>`) because different steps can use different backends. `#[async_trait]` (from the `async-trait` crate) is used to make the trait object-safe — it desugars the `async fn` into a `-> Pin<Box<dyn Future>>` return type. The `Send + Sync` bounds are required for the boxed trait object to be held across `.await` points in the tokio runtime.

### 5.1 Output Format Negotiation

Backends declare their supported output formats via `supported_formats()`. The engine resolves the effective format as follows:

1. If the backend definition has `output_format` explicitly set, use that format (the "downgrade" toggle)
2. Otherwise, use the first format from `supported_formats()` that the backend supports — backends list formats in their own preference order, and Smithers picks the best one

The three formats, in order of fidelity:

| Format | Description | Signal extraction |
|--------|-------------|-------------------|
| **ACP** | Agent Communication Protocol — structured JSON with metadata (cost, tokens, timing) | Signal parsed from a dedicated `signal` field in the JSON envelope |
| **JSON** | Structured JSON output (no ACP envelope) | Signal parsed from a `signal` field in the JSON object |
| **TEXT** | Plain text output | Last-match signal parsing (current v1 behavior — scan lines in reverse) |

ACP is the highest-fidelity format because it provides structured metadata alongside the signal, enabling future features like cost tracking and timing analysis. JSON is a middle ground — structured output without the full ACP envelope. TEXT is the simplest and most universal — any CLI that prints to stdout works.

**v1 simplification**: For v1 (Claude Code only), Smithers uses the first format the backend reports as supported (which will likely be ACP). The full negotiation logic and downgrade toggle are designed now but will only be exercised once multiple backends or explicit `output_format` overrides are configured post-v1.

### 5.2 Streaming Toggle

When `streaming = true` (the default), backend output is streamed line-by-line to the terminal as it arrives. When `streaming = false`, the full output is buffered and only displayed once the backend process completes. The streaming toggle is passed to `invoke()` so each backend implementation can adjust its behavior accordingly.

### 5.3 Supported Backends

**v1 ships with Claude Code only.** The backends below are designed here so the trait and output format negotiation accommodate them from the start, but only Claude Code will be implemented in v1. Post-v1, adding a new backend requires only implementing the trait in a new file within `src/backend/` and registering it in the backend factory.

| Backend | CLI Command | Supported Formats | Notes |
|---------|-------------|-------------------|-------|
| **Claude Code** | `claude` | ACP, JSON, TEXT | `--print` for text mode, `--output-format json` for JSON, ACP via `--output-format stream-json` |
| **Aider** | `aider` | TEXT | LLM-powered coding assistant, plain text output |
| **Goose** | `goose` | TEXT | AI coding agent by Block |
| **OpenHands** | `openhands` | TEXT | Open-source coding agent (formerly OpenDevin) |
| **ForgeCode** | `forgecode` | ACP, JSON, TEXT | AI coding agent with ACP support |
| **Opencode** | `opencode` | TEXT | Terminal-based AI coding tool |
| **Oh-my-pi** | `oh-my-pi` | TEXT | Raspberry Pi-focused AI assistant |
| **Pi** | `pi` | TEXT | AI assistant CLI |
| **Antigravity ACP** | `antigravity` | ACP | ACP-native agent (ACP-only) |

Each backend is implemented as a separate subdirectory within `src/backend/` (e.g., `claude_code/`, `aider/`, `goose/`). All backends share the same `Backend` trait — the engine is backend-agnostic. Adding a new backend requires only implementing the trait and registering it in the backend factory.

### 5.4 Claude Code Implementation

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
4. If the process was killed by a signal (no exit code), return `BackendError::ProcessKilled`
5. On non-zero exit code, return `BackendError::ProcessFailed`
6. On success, return the full buffered output

On Unix, `ExitStatus::code()` returns `None` when the process was killed by a signal (SIGKILL, SIGTERM, etc.). This case must be handled distinctly from a non-zero exit — it typically indicates an external kill, not a backend logic failure.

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

Stderr from the backend is **inherited** (`Stdio::inherit()`) — passed through directly to the terminal so the user sees backend diagnostics. Stderr is not captured or included in `last_output`. This same approach applies to hooks (Section 6.3).

---

## 6. Engine (State Machine Executor)

The engine is the core of Smithers. It is a sequential loop — no concurrency within a run.

### LOOP_COMPLETE

The PRD describes `LOOP_COMPLETE` as a magic string that agents emit directly in their output. This design refines that: `LOOP_COMPLETE` is a **transition target**, not a signal. Agents emit their declared signals (e.g., `PASS`), and the loop TOML maps those signals to `LOOP_COMPLETE` via the transitions table. This is more explicit — the agent doesn't need to know about loop control flow, and every completion path is visible in the loop definition. Signal parsing only accepts signals declared in the agent's `outputs` frontmatter.

### 6.1 Execution Algorithm

```
fn run(workflow, config, feature, resume) -> Result<()>:
    install SIGINT handler (see Section 6.5)
    agents = load all agent files referenced by workflow
    backend_pool = resolve backends for each agent step
    create features/<feature>/ directory if it doesn't exist

    if resume:
        checkpoint = load checkpoint from features/<feature>/
            ?? return Err(CheckpointNotFound)
        if loop_name is provided and checkpoint.loop_name != loop_name:
            return Err(CheckpointLoopMismatch)
        step = resolve next step from checkpoint.last_signal
        iteration = checkpoint.iteration
    else:
        step = workflow.entry
        iteration = 0

    // On resume, last_output is unavailable — the checkpoint stores only the
    // signal name, not the full output. See "Known limitation" note below.
    last_output = None

    while iteration < workflow.max_iterations:
        iteration += 1

        match step.type:
            Agent =>
                retries = 0
                max_retries = step.max_retries.unwrap_or(config.max_retries)
                loop:  // retry loop
                    result = run_agent_step(step, agents, last_output, backend_pool)
                    match result:
                        Ok(sig) =>
                            write_checkpoint(feature, workflow, step, sig, iteration)
                            last_output = captured output
                            break
                        Err(InvalidSignal) if retries < max_retries =>
                            retries += 1
                            inject error context into prompt, retry
                        Err(BackendError) if retries < max_retries =>
                            retries += 1
                            retry (no prompt injection — backend didn't run)
                        Err(e) =>
                            return Err(abort with context)

            Hook =>
                result = run_hook_step(step, last_output)
                match result:
                    Ok(sig) =>
                        write_checkpoint(feature, workflow, step, sig, iteration)
                        last_output = captured output
                    Err(HookError::ProcessKilled) =>
                        return Err(abort — hook killed by signal)
                    Err(HookError::InsufficientTransitions) =>
                        return Err(abort — hook exited non-zero
                            but has no fail transition)

        next = step.transitions[signal]
        if next == "LOOP_COMPLETE":
            return Ok(())
        step = workflow.steps[next]

    return Err(MaxIterationsExceeded)
```

**Known limitation — `last_output` on resume**: The checkpoint stores the signal name but not the full captured output. After resume, the first step runs with `last_output = None`, meaning it will not receive the previous step's output in its prompt (agent) or stdin (hook). This is acceptable because agents operate on the filesystem and can observe prior work directly. Agents should not assume `last_output` is always present.

The retry loop is agent-only. Hooks are deterministic and have no retry mechanism. A hook that exits non-zero follows its `fail` transition (via `signal_from_exit_status`, Section 8). A hook killed by an OS signal or with insufficient transitions aborts the loop. The `Err` path for hooks covers only these fatal cases — a non-zero exit that maps to a valid transition is `Ok(signal)`, not an error.

**PRD deviation — hook retries**: The PRD's failure handling section states "When a step fails … Smithers retries the step" which implies hooks are retried. This design does not retry hooks because they are deterministic — re-running the same script with the same input produces the same result. Retrying would waste time without changing the outcome. Only agent steps (which involve non-deterministic LLM output) benefit from retries.

### 6.2 Agent Step Execution

1. **Assemble the prompt**:
   - Start with the agent's `prompt_body`
   - If `last_output` is `Some(text)` **and** `text` is non-empty, append it under a `## Previous Step Output` header. If `last_output` is `None` or empty, omit this section entirely (don't append an empty header)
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
2. If `last_output` is `Some(text)` and non-empty, pipe it to the hook's **stdin**. Otherwise, stdin is connected to `/dev/null`
3. Tee stdout to the terminal and to a buffer (same approach as backend output streaming). Stderr is **inherited** (passed through to terminal, not captured) — identical to backend stderr handling
4. Wait for exit
5. Map exit status to signal via `signal_from_exit_status` (Section 8):
   - Process killed by signal (no exit code) → return `Err(HookError::ProcessKilled)`
   - Exit 0 → `Ok(first key)` in `transitions` (by insertion order)
   - Non-zero → `Ok(second key)` in `transitions`
   - Non-zero with < 2 transitions → return `Err(HookError::InsufficientTransitions)`
6. Return the signal and captured stdout

Hooks do not have a retry mechanism — they are deterministic (see PRD deviation note in Section 6.1).

### 6.4 `last_output` Propagation

The output of each step (the full captured stdout) is carried forward as `last_output` and made available to the next step. For agent steps, it is injected into the prompt. For hook steps, it is piped to stdin. This creates a natural data pipeline through the state machine without requiring shared memory or files.

### 6.5 Graceful Shutdown (SIGINT / Ctrl-C)

When the user presses Ctrl-C, Smithers must shut down cleanly rather than retrying the killed step. Without explicit handling, a SIGINT would kill the child process, causing `invoke()` to return `BackendError::ProcessKilled`, which the retry logic would re-attempt — the opposite of what the user wants.

**Implementation**:

1. Install a SIGINT handler at engine startup using `tokio::signal::ctrl_c()` or a shared `AtomicBool` flag
2. After each child process completes, check the shutdown flag before proceeding
3. If the flag is set:
   - Write a checkpoint for the last successfully completed step (if any)
   - Return `Err(SmithersError::Interrupted)`
4. The child process itself receives SIGINT directly (it shares the process group) — Smithers does not need to forward the signal

The key insight is that SIGINT is checked **between steps**, not mid-invocation. The current child process is allowed to die naturally (the OS delivers SIGINT to the process group). Smithers then observes the `ProcessKilled` error, checks the shutdown flag, and exits instead of retrying.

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

### Signal Case Sensitivity

Signal matching is **case-sensitive** — `PASS` and `pass` are distinct signals. The convention is **UPPER_SNAKE_CASE** for all signal names (e.g., `PASS`, `FAIL`, `LOOP_COMPLETE`, `NEEDS_REVIEW`). This makes signals visually distinct from prose in agent output and reduces false-positive matches.

Note: the PRD examples use lowercase signals (`pass`, `fail`, `complete`). This design standardizes on uppercase. Agent authors and loop TOML files must use the same case consistently — validation check #6 enforces exact match between transition keys and declared agent outputs.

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
fn signal_from_exit_status(
    status: ExitStatus,
    transitions: &IndexMap<String, String>,
) -> Result<String> {
    let code = status.code()
        .ok_or(HookError::ProcessKilled)?;
    let keys: Vec<&String> = transitions.keys().collect();
    match (code, keys.len()) {
        (0, n) if n >= 1 => Ok(keys[0].clone()),
        (_, n) if n >= 2 => Ok(keys[1].clone()),
        _ => Err(HookError::InsufficientTransitions),
    }
}
```

The function takes `ExitStatus` rather than a bare `i32` so the killed-by-signal case (`code()` returns `None`) is handled explicitly.

**Convention**: hook transitions should be declared as `PASS` first, `FAIL` second. Validation (Section 9) rejects hook steps with fewer than two transitions (check #12) because a single-transition hook would crash at runtime if the hook exits non-zero.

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
| 7 | Every declared agent output has a corresponding transition entry (no unhandled signals) | Error |
| 8 | Every transition target is either `LOOP_COMPLETE` or a step defined in the loop | Error |
| 9 | Default backend is defined in config | Error |
| 10 | Every per-step `backend` override references a backend defined in config | Error |
| 11 | Backend CLI is found in `PATH` (for default and all referenced per-step backends) | Error |
| 12 | Hook steps have at least 2 transitions | Error |
| 13 | No step is named `LOOP_COMPLETE` (reserved as a transition target) | Error |
| 14 | No backend is named `"default"` (conflicts with `#[serde(flatten)]`) | Error |
| 15 | Steps unreachable from `entry` (not a transition target and not `entry`) | Warning |
| 16 | On `--resume`: checkpoint file exists for the given feature | Error |
| 17 | On `--resume`: checkpoint's `loop_name` matches `--loop` argument (if provided) | Error |
| 18 | On `--resume`: checkpoint's `current_step` and its transition target exist in the current loop | Error |

### Implementation

```rust
struct ValidationResult {
    errors: Vec<ValidationError>,
    warnings: Vec<ValidationWarning>,
}

fn validate(config: &Config, workflow: &Workflow, smithers_dir: &Path) -> ValidationResult
```

Errors are fatal — `smithers run` exits non-zero. Warnings are printed but execution proceeds.

### Graph Reachability (Check #15)

Build an adjacency set from all transitions. Walk from `entry`, collecting visited steps. Any step not visited is unreachable. This is a simple BFS/DFS — no need for a graph library.

---

## 10. Checkpoint and Resume

### Write Path

After each step completes successfully, the engine writes `checkpoint.toml` atomically:

```rust
fn write_checkpoint(feature_dir: &Path, checkpoint: &Checkpoint) -> Result<()> {
    let content = toml::to_string(checkpoint)?;
    let tmp_path = feature_dir.join("checkpoint.toml.tmp");
    let final_path = feature_dir.join("checkpoint.toml");
    fs::write(&tmp_path, content)?;
    fs::rename(&tmp_path, &final_path)?;
    Ok(())
}
```

Write to a temp file in the same directory, then rename. Rename is atomic on POSIX filesystems, so a kill mid-write cannot produce a corrupt checkpoint.

Note: if the engine successfully executes a step but is killed before the checkpoint write completes, the step will be re-executed on resume. This is at-least-once execution — acceptable because agents operate on the filesystem and can observe prior work.

### Read Path (Resume)

When `--resume` is used:

1. Load `checkpoint.toml` from `.smithers/features/<feature>/`
   - If the file does not exist, return `SmithersError::CheckpointNotFound` with a message naming the feature
2. Validate that `checkpoint.loop_name` matches the `--loop` argument (if provided)
3. Validate that `checkpoint.current_step` exists in the current loop definition
4. Resolve the next step by looking up `checkpoint.last_signal` in the transitions of `checkpoint.current_step`
   - If the transition target is a step that no longer exists in the loop, return `SmithersError::CheckpointStale`
5. Set `iteration = checkpoint.iteration`
6. Enter the engine loop at the resolved next step

If the checkpoint indicates the last step produced a signal that maps to `LOOP_COMPLETE`, the run exits immediately — it was already finished.

These checks catch the case where the loop TOML was edited between runs — a checkpoint referencing a deleted step produces a clear error instead of a panic.

**Note on `last_output`**: The checkpoint does not store the previous step's captured output — only the signal name. On resume, the first step runs with `last_output = None`. This is a deliberate trade-off: storing full output would make checkpoints arbitrarily large (a verbose test suite could produce megabytes). Agents that need context from prior steps should read from the filesystem rather than depending on `last_output`.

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
- `--loop <name>` resolves to the file `.smithers/loops/<name>.toml`. The name is a bare identifier, not a path.
- `loop_name` is `Option<String>` because `--resume` can infer the loop from the checkpoint. If neither `--loop` nor `--resume` is provided, this is caught as a CLI-level error before validation runs (clap cannot express this constraint declaratively, so it requires manual checking in `main.rs`).
- `#[arg(long = "loop")]` is required — without the explicit rename, clap would derive the flag as `--loop-name`.

### `smithers init`

Creates the `.smithers/` directory tree with:
- `config.toml` — default backend configuration
- `agents/` — one example agent file
- `loops/` — one example loop file
- `hooks/` — one example hook script (marked executable)
- `.gitignore` — containing `features/`

If `.smithers/` already exists, exit with an error — don't silently overwrite.

### Exit Codes

| Code | Meaning |
|------|---------|
| 0 | Loop completed successfully (`LOOP_COMPLETE` reached) |
| 1 | Pre-run validation failed (includes missing config, checkpoint-not-found on resume, stale checkpoint) |
| 2 | Loop aborted (max iterations or max retries exceeded) |
| 3 | Runtime error (backend crash, I/O failure, `.smithers/` not found, etc.) |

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
    // Skip the opening "---" and its trailing newline(s)
    let after_first = content[3..].trim_start_matches(['\n', '\r']);
    // Find the closing delimiter: must be "---" on its own line
    let end = after_first.find("\n---\n")
        .or_else(|| after_first.find("\n---\r\n"))
        .ok_or(AgentParseError::MissingFrontmatter)?;
    let yaml = &after_first[..end];
    let frontmatter: AgentFrontmatter = serde_yaml::from_str(yaml)?;
    // Body starts after the closing "---\n"
    let delim_len = if after_first[end..].starts_with("\n---\r\n") { 6 } else { 5 };
    let body = after_first[end + delim_len..].trim_start().to_string();
    // ...
}
```

The closing delimiter match uses `"\n---\n"` (not just `"\n---"`) to avoid false matches on lines like `----` or `---foo`. Both `\n` and `\r\n` line endings are handled for cross-platform compatibility.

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

    #[error("hook error: {0}")]
    Hook(#[from] HookError),

    #[error("no .smithers/ directory found (run `smithers init` to create one)")]
    SmithersDirNotFound,

    #[error("no checkpoint found for feature '{feature}' — cannot resume a run that never started")]
    CheckpointNotFound { feature: String },

    #[error("checkpoint references step '{step}' which no longer exists in the loop (was the loop TOML edited between runs?)")]
    CheckpointStale { step: String },

    #[error("checkpoint error: {0}")]
    Checkpoint(String),

    #[error("interrupted by user (Ctrl-C)")]
    Interrupted,

    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(thiserror::Error, Debug)]
enum BackendError {
    #[error("process killed by signal (no exit code)")]
    ProcessKilled,

    #[error("process exited with code {code}")]
    ProcessFailed { code: i32 },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(thiserror::Error, Debug)]
enum HookError {
    #[error("hook process killed by signal (no exit code)")]
    ProcessKilled,

    #[error("hook exited non-zero but has fewer than 2 transitions — cannot determine fail signal")]
    InsufficientTransitions,
}
```

`ValidationResult` requires a manual `Display` implementation since `#[error("validation failed:\n{0}")]` uses it via the format string. The implementation should join all error messages with newlines and append warnings (prefixed with "warning:") after errors.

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

**Note on `last_output` size**: The previous step's output is included in full. A step that produces very large output (e.g., a verbose test suite) could consume a significant portion of the backend's context window. For v1 this is accepted — the user controls output volume through their agents and hooks. A future version may introduce truncation or a configurable size cap.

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
# output_format = "text"    # Optional: force "acp", "json", or "text" (auto-negotiate if unset)
# streaming = false          # Optional: disable streaming (default: true)

# Global default for agent step retries (overridable per-step in loop TOML)
max_retries = 5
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

[steps.greet.transitions]
DONE = "check"

[steps.check]
hook = "hooks/example.sh"

[steps.check.transitions]
PASS = "LOOP_COMPLETE"
FAIL = "greet"
```

This wires the example agent into a hook step, demonstrating both step types and a transition cycle (the hook can send control back to the agent on failure).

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
| `agent/` | Frontmatter parsing, missing fields, malformed YAML, prompt body extraction |
| `workflow/` | TOML parsing, step variant detection (agent vs hook), transition deserialization |
| `config/` | Config parsing, backend resolution, missing defaults |
| `validation/` | Each validation check in isolation using constructed test data |
| `engine/` | Signal parsing (last-match, no-match, exact-line-match) |
| `checkpoint/` | Round-trip serialize/deserialize, resume resolution |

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

```rust
fn find_smithers_dir() -> Result<PathBuf, SmithersError> {
    let mut dir = std::env::current_dir()?;
    loop {
        let candidate = dir.join(".smithers");
        if candidate.is_dir() {
            return Ok(candidate);
        }
        if !dir.pop() {
            return Err(SmithersError::SmithersDirNotFound);
        }
    }
}
```

The walk stops at the filesystem root. If no `.smithers/` is found, the error message should tell the user to run `smithers init`.

---

## 19. Future Extension Points

These are not part of v1 but the design accommodates them without refactoring:

- **New backends**: Implement the `Backend` trait in a new file within `src/backend/` and register it in the backend factory. The engine is backend-agnostic.
- **`smithers validate` command**: Call `validation::validate()` and exit. The validation module is already decoupled from the engine.
- **Cost tracking**: ACP-format backends already return structured metadata. Wrap the `Backend` trait in a decorator that extracts token/cost data. The engine doesn't need to change.
- **Stuck loop detection**: Track the last N `(step, signal)` pairs in the engine loop. If they cycle, abort. Contained entirely within the `engine/` module.
