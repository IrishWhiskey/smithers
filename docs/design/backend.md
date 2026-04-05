# Backend

## Backend Trait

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

---

## Output Format Negotiation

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

---

## Streaming Toggle

When `streaming = true` (the default), backend output is streamed line-by-line to the terminal as it arrives. When `streaming = false`, the full output is buffered and only displayed once the backend process completes. The streaming toggle is passed to `invoke()` so each backend implementation can adjust its behavior accordingly.

---

## Supported Backends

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

Each backend is implemented as a separate subdirectory within `src/backend/` (e.g., `claude_code/`, `aider/`, `goose/`). All backends share the same `Backend` trait — the engine is backend-agnostic.

---

## Claude Code Implementation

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

### Prompt Delivery

The prompt is written to the child process's stdin (piped), then stdin is closed. This avoids shell escaping issues that arise from passing prompts as command-line arguments and removes length limits imposed by `ARG_MAX`.

### Output Streaming (Tee)

The child process's stdout is set to `Stdio::piped()`. A read loop consumes stdout line-by-line, printing each line to the real terminal (`io::stdout`) and appending to a `String` buffer. When the child exits, the buffer is returned for signal parsing.

```
  smithers process
  ┌──────────────────────────────────────┐
  │  spawn claude --print                │
  │       stdin  <── prompt              │
  │       stdout ──┬──> terminal         │  (real-time)
  │                └──> buffer           │  (for signal parsing)
  └──────────────────────────────────────┘
```

Stderr from the backend is **inherited** (`Stdio::inherit()`) — passed through directly to the terminal so the user sees backend diagnostics. Stderr is not captured or included in `last_output`. This same approach applies to hooks.
