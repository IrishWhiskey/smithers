# Backend

## Backend Trait

```rust
#[derive(Debug, Clone, Default)]
struct InvokeParams {
    model: Option<String>,
    params: HashMap<String, String>,
}

#[async_trait]
trait Backend: Send + Sync {
    /// The output formats this backend supports, in order of preference.
    fn supported_formats(&self) -> &[OutputFormat];

    /// The command name for this backend (for validation / PATH checks).
    fn command(&self) -> &str;

    /// Invoke the backend with the given prompt and per-step parameters.
    /// If streaming is enabled, streams raw output to stdout in real-time.
    /// Returns the full captured output for signal parsing. Default-provided:
    /// delegates to `invoke_quiet` with `quiet = false`.
    async fn invoke(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
        params: &InvokeParams,
    ) -> Result<String, BackendError> { ... }

    /// Like `invoke`, but with an explicit `quiet` flag. Required — every
    /// implementation provides this; `invoke` is the convenience wrapper.
    async fn invoke_quiet(
        &self,
        prompt: &str,
        format: OutputFormat,
        streaming: bool,
        quiet: bool,
        params: &InvokeParams,
    ) -> Result<String, BackendError>;
}
```

The engine needs dynamic dispatch (`Box<dyn Backend>`) because different steps can use different backends. `#[async_trait]` (from the `async-trait` crate) is used to make the trait object-safe — it desugars the `async fn` into a `-> Pin<Box<dyn Future>>` return type. The `Send + Sync` bounds are required for the boxed trait object to be held across `.await` points in the tokio runtime.

`invoke_quiet`'s `quiet` flag exists for the parallel step (see [data-models.md](data-models.md)): when several agents run concurrently, letting each one echo raw output to stdout would interleave their output into an unreadable mess, so the parallel step passes `quiet = true` and renders its own per-item progress instead. `run_command` (the shared process-spawning helper both `invoke` and `invoke_quiet` bottom out in) takes the same flag and simply skips the stdout echo when `streaming` is `false` and `quiet` is `true`; streamed output is unaffected since the parallel step always invokes with `streaming = false`.

---

## Per-Step Parameters

Backend parameters are resolved per-step using a layered config with the resolution order: **step > global config > backend impl defaults**.

```rust
InvokeParams {
    model: step.backend.model OR config.backend.model OR None,
    params: config.backend.params MERGED WITH step.backend.params (step wins),
}
```

`model` is a first-class field because every AI CLI has it. All other backend-specific tunables (e.g., `effort` for Claude Code) go through the `params` key-value map. Each backend implementation translates params to its own CLI flags — `ClaudeCodeBackend` maps `effort = "high"` to `--effort high`, a `CustomBackend` uses `--<key> <value>` by convention.

This avoids the combinatorial explosion of defining separate backend entries for every model/effort combination, while keeping the schema stable across backends.

### Engine-Level `caveman` Field

`caveman` is a first-class typed field on `[backend]` (and on per-step `[steps.x.backend]` overrides), parallel to `model`. It is **not** part of `[backend.params]` and **never** flows to the backend CLI — it configures engine behaviour only.

```toml
[backend]
name = "claude"
caveman = "full"

[backend.params]
effort = "high"
```

Per-step override:

```toml
[steps.code.backend]
caveman = "off"
params = { effort = "low" }
```

| Purpose | Valid values |
|---------|--------------|
| Inject a response-style compression preamble into the agent prompt before `## Output Signals`. See `docs/design/prompt-assembly.md`. | `lite`, `full`, `ultra`, `wenyan-lite`, `wenyan-full`, `wenyan-ultra`, `off` |

Values are case-insensitive. The sentinel `off` disables caveman for a step even when a global default is set. Each layer (global + per-step) is parsed independently — a valid step override does not mask a malformed global, and vice versa. Pre-run validation rejects any other value with `ValidationError::InvalidCavemanLevel`, so malformed configs fail fast before any backend is invoked.

The field lives exclusively on `[backend]` / `[steps.x.backend]`. It has no presence in `[backend.params]`, which remains a pure pass-through namespace forwarded verbatim to the backend CLI.

---

## Invariant Args

Known backends bake their structurally required args into code. These are args that Smithers requires for correct operation — the user never configures them:

| Backend | Invariant Args | Why |
|---------|---------------|-----|
| **Claude Code** | `--dangerously-skip-permissions` | Required for autonomous operation |
| **Claude Code** | `--print` or `--output-format` | Controlled by output format negotiation |

Custom backends define their invariant args in `config.toml`:

```toml
[backend.custom.my-tool]
command = "./my-wrapper.sh"
invariant_args = ["--batch", "--no-interactive"]
```

---

## Output Format Negotiation

Backends declare their supported output formats via `supported_formats()`. The engine resolves the effective format by picking the first format from the backend's list.

The three formats, in order of fidelity:

| Format | Description | Signal extraction |
|--------|-------------|-------------------|
| **ACP** | Agent Communication Protocol — stream-json with metadata (cost, tokens, timing) | Text extracted from assistant message content blocks, then scanned with last-match |
| **JSON** | Structured JSON output (no ACP envelope) | Attempts `signal` field in JSON; falls back to last-match text scanning |
| **TEXT** | Plain text output | Last-match signal parsing (scan lines in reverse) |

ACP is the highest-fidelity format because it provides structured metadata alongside the signal, enabling future features like cost tracking and timing analysis. JSON is a middle ground — structured output without the full ACP envelope. TEXT is the simplest and most universal — any CLI that prints to stdout works.

Custom backends default to TEXT-only, since we cannot assume they support structured formats.

---

## Streaming Toggle

When `streaming = true` (the default), backend output is streamed line-by-line to the terminal as it arrives. When `streaming = false`, the full output is buffered and only displayed once the backend process completes. The streaming toggle is passed to `invoke()` so each backend implementation can adjust its behavior accordingly.

---

## Known vs Custom Backends

**Known backends** (e.g., `"claude"`) are registered in the factory. They:
- Bake in their own command name and invariant args
- Translate `model` and `params` to backend-specific CLI flags
- Declare their supported output formats
- Require zero user configuration beyond being selected

**Custom backends** are user-defined in `config.toml` under `[backend.custom.<name>]`. They:
- Specify `command` and optional `invariant_args`
- Translate `model` to `--model <value>` by convention
- Translate `params` to `--<key> <value>` by convention
- Default to TEXT-only output format

To add a new known backend, implement the `Backend` trait in a new file within `src/backend/` and register it in the factory.

### Supported Known Backends

**v1 ships with Claude Code only.** The backends below are designed here so the trait and output format negotiation accommodate them from the start, but only Claude Code will be implemented in v1.

| Backend | CLI Command | Supported Formats | Notes |
|---------|-------------|-------------------|-------|
| **Claude Code** | `claude` | ACP, JSON, TEXT | `--print` for text mode, `--output-format json` for JSON, ACP via `--print --verbose --output-format stream-json` |

Post-v1 candidates: Codex, Aider, Goose, Cursor CLI, ForgeCode, and others.

---

## Claude Code Implementation

```rust
#[derive(Debug, Default)]
struct ClaudeCodeBackend;
```

`ClaudeCodeBackend` has no configuration fields — all args are computed at invocation time:

1. **Invariant args**: `--dangerously-skip-permissions` (always)
2. **Format args**: `--print` (text), `--output-format json` (JSON), `--print --verbose --output-format stream-json` (ACP)
3. **Model**: `--model <model>` if set in `InvokeParams`
4. **Params**: `--<key> <value>` for each entry (e.g., `--effort high`)

`invoke()` does the following:

1. Build the full argument list from invariant args + format + params
2. Spawn the process via `tokio::process::Command` with the prompt passed on **stdin** (piped)
3. Stream stdout line-by-line: write each line to the terminal **and** append to an internal buffer
4. Wait for the process to exit
5. If the process was killed by a signal (no exit code), return `BackendError::ProcessKilled`
6. On non-zero exit code, return `BackendError::ProcessFailed`
7. On success, return the full buffered output

### Prompt Delivery

The prompt is written to the child process's stdin (piped), then stdin is closed. This avoids shell escaping issues that arise from passing prompts as command-line arguments and removes length limits imposed by `ARG_MAX`.

### Output Streaming (Tee)

The child process's stdout is set to `Stdio::piped()`. A read loop consumes stdout line-by-line, printing each line to the real terminal (`io::stdout`) and appending to a `String` buffer. When the child exits, the buffer is returned for signal parsing.

```
  smithers process
  ┌──────────────────────────────────────┐
  │  spawn claude --dangerously-skip-permissions --print --model opus --effort high
  │       stdin  <── prompt              │
  │       stdout ──┬──> terminal         │  (real-time)
  │                └──> buffer           │  (for signal parsing)
  └──────────────────────────────────────┘
```

Stderr from the backend is **inherited** (`Stdio::inherit()`) — passed through directly to the terminal so the user sees backend diagnostics. Stderr is not captured. This same approach applies to hooks.
