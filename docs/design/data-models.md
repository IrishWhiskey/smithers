# Data Models

## Config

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
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    custom: HashMap<String, CustomBackendDef>,
}

#[derive(Deserialize)]
struct CustomBackendDef {
    command: String,
    #[serde(default)]
    invariant_args: Vec<String>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum OutputFormat {
    Acp,   // highest fidelity — structured JSON with metadata
    Json,  // structured JSON output
    Text,  // plain text with last-match signal parsing
}
```

The config is minimal for known backends — just `default` and optionally `model`. Known backends (e.g., `"claude"`) have their command and invariant args baked into code, so users don't need to configure them.

Custom backends are defined under `[backend.custom.<name>]` with a `command` and optional `invariant_args`.

`model` at the `[backend]` level is the global default model for all steps. Per-step overrides take precedence.

Example `config.toml`:

```toml
[backend]
default = "claude"
model = "sonnet"          # optional global default

max_retries = 5

# Only needed for custom (non-built-in) backends:
# [backend.custom.my-tool]
# command = "./my-wrapper.sh"
# invariant_args = ["--batch"]
```

---

## Agent

Parsed from `.smithers/agents/<name>.md`.

```rust
struct Agent {
    name: String,
    description: String,
    outputs: IndexMap<String, String>,  // signal name -> description
    prompt_body: String,                // system prompt: everything below the frontmatter
}
```

`outputs` uses `IndexMap` to preserve declaration order. This ensures deterministic prompt assembly — the auto-appended signal section always lists signals in the order the agent author declared them.

The `name` field is used for logging and error messages (e.g., "agent 'reviewer' emitted invalid signal"). It is not used for lookup — agents are referenced by file path in loop TOML. Agent names do not need to match their filenames, but should be unique within a workflow for clear diagnostics.

---

## Workflow (Loop)

Parsed from `.smithers/loops/<name>.toml`.

```rust
#[derive(Deserialize)]
struct Workflow {
    name: String,
    entry: String,
    max_iterations: u32,
    steps: IndexMap<String, Step>,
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
    backend: Option<BackendStepConfig>,
    max_retries: Option<u32>,
    transitions: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum BackendStepConfig {
    Name(String),
    Full(BackendStepOverride),
}

#[derive(Deserialize)]
struct BackendStepOverride {
    name: Option<String>,
    model: Option<String>,
    params: HashMap<String, String>,
}

#[derive(Deserialize)]
struct HookStep {
    hook: PathBuf,
    transitions: IndexMap<String, String>,
}
```

### Per-Step Backend Configuration

The `backend` field on `AgentStep` supports two TOML forms via an untagged enum:

**String form** — just selects the backend type:
```toml
[steps.designer]
agent = "agents/designer.md"
backend = "codex"
```

**Table form** — full override with model and params:
```toml
[steps.designer]
agent = "agents/designer.md"

[steps.designer.backend]
name = "claude"              # optional, defaults to config.backend.default
model = "opus"               # overrides config.backend.model
params = { effort = "high" } # backend-specific key-value pairs
```

Resolution order for model: step.backend.model > config.backend.model > none.

`max_retries` is `Option<u32>` on the step — when omitted in the loop TOML, the engine falls back to `Config.max_retries` (which itself defaults to 5). This allows a global default in `config.toml` with per-step overrides in the loop TOML.

The `Step` enum uses `#[serde(untagged)]` — serde distinguishes the variants by the presence of the `agent` or `hook` key. `HookStep.transitions` uses `IndexMap` because exit-code-to-signal mapping depends on declaration order.

Agent and hook paths in step definitions (e.g., `agent = "agents/example.md"`, `hook = "hooks/test.sh"`) are resolved relative to the `.smithers/` directory.

**Caveat — untagged deserialization**: `#[serde(untagged)]` produces poor error messages on malformed input. When deserialization fails, serde reports the error from the *last* variant attempted (`HookStep`), not the one the user intended. A typo like `agnet = "..."` would produce an error about `hook` being missing. If this proves painful in practice, replace with a custom deserializer that inspects key presence directly.

**Caveat — unknown fields**: Neither `AgentStep` nor `HookStep` uses `#[serde(deny_unknown_fields)]`, so extra keys (e.g., `max_retries` on a hook step) are silently ignored. This is a deliberate trade-off: rejecting unknown fields is incompatible with `#[serde(untagged)]` (serde needs to try both variants without hard-failing on extra keys). Validation catches the important semantic errors instead (e.g., check #12 for hook transition count).

---

## Checkpoint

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
    prompt: String,          // the user's task prompt (--prompt flag)
}
```

The struct fields use Rust-friendly names (`loop_name`, `last_signal`) but serialize to the TOML keys defined in the PRD (`loop`, `last_output`) via `#[serde(rename)]`.

The `prompt` field stores the user's task prompt so that `--resume` can continue with the same task. On resume, the checkpoint's prompt is used unless `--prompt` is explicitly provided (same override pattern as `--loop`).
