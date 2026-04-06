# Data Models

## Config

Parsed from `.smithers/config.toml`.

```rust
#[derive(Deserialize)]
struct Config {
    backend: BackendConfig,
    #[serde(default = "default_max_retries")]
    max_retries: u32,
    /// Maximum bytes of previous step output included in prompts.
    /// Defaults to 50 KB (51200). Set to 0 to disable truncation.
    #[serde(default = "default_max_output_bytes")]
    max_output_bytes: usize,
}

fn default_max_retries() -> u32 { 5 }
fn default_max_output_bytes() -> usize { 50 * 1024 }

#[derive(Deserialize)]
struct BackendConfig {
    name: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    params: HashMap<String, String>,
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

The config is minimal for known backends — just `name` and optionally `model`. Known backends (e.g., `"claude"`) have their command and invariant args baked into code, so users don't need to configure them.

`model` at the `[backend]` level is the global default model for all steps. Per-step overrides take precedence.

`params` at the `[backend]` level provides global default key-value pairs passed to the backend CLI (e.g., `effort = "high"`). Per-step params are merged on top of these, with step-level values winning on conflict.

Custom backends are defined under `[backend.custom.<name>]` with a `command` and optional `invariant_args`.

`max_output_bytes` controls how many bytes of the previous step's raw output are included in the assembled prompt. Output exceeding this limit is truncated with a `[... output truncated ...]` marker. Defaults to 50 KB. Set to `0` to disable truncation.

Example `config.toml`:

```toml
[backend]
name = "claude"
model = "opus"            # optional global default

[backend.params]
effort = "high"           # backend-specific key-value pairs

max_retries = 5
# max_output_bytes = 51200  # default: 50 KB (0 = no limit)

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
name = "claude"              # optional, defaults to config.backend.name
model = "opus"               # overrides config.backend.model
params = { effort = "high" } # backend-specific key-value pairs
```

Resolution order for model: step.backend.model > config.backend.model > none.
Resolution order for params: step.backend.params merged on top of config.backend.params (step wins on conflict).

`max_retries` is `Option<u32>` on the step — when omitted in the loop TOML, the engine falls back to `Config.max_retries` (which itself defaults to 5). This allows a global default in `config.toml` with per-step overrides in the loop TOML.

The `Step` enum uses `#[serde(untagged)]` — serde distinguishes the variants by the presence of the `agent` or `hook` key. `HookStep.transitions` uses `IndexMap` because exit-code-to-signal mapping depends on declaration order.

Agent and hook paths in step definitions (e.g., `agent = "agents/example.md"`, `hook = "hooks/test.sh"`) are resolved relative to the `.smithers/` directory.

**Caveat — untagged deserialization**: `#[serde(untagged)]` produces poor error messages on malformed input. When deserialization fails, serde reports the error from the *last* variant attempted (`HookStep`), not the one the user intended. A typo like `agnet = "..."` would produce an error about `hook` being missing. If this proves painful in practice, replace with a custom deserializer that inspects key presence directly.

**Caveat — unknown fields**: Both `AgentStep` and `HookStep` use `#[serde(deny_unknown_fields)]` to reject typos and misplaced keys at parse time. This interacts with `#[serde(untagged)]` on the `Step` enum — if a key is misspelled (e.g., `agnet` instead of `agent`), serde reports the error from the *last* variant attempted (`HookStep`), not the one the user intended. Validation catches the remaining semantic errors (e.g., check #12 for hook transition count).

---

## Checkpoint

Written to and read from `.smithers/features/<feature>/checkpoint.toml`.

```rust
#[derive(Serialize, Deserialize)]
struct Checkpoint {
    #[serde(rename = "loop")]
    loop_name: String,       // which loop was running
    current_step: String,    // step that just completed
    last_signal: String,     // the signal that step produced
    #[serde(default)]
    last_output: String,     // raw stdout from the last completed step
    iteration: u32,          // total steps executed so far
    prompt: String,          // the user's task prompt (--prompt flag)
}
```

`last_output` stores the raw stdout from the last completed step. On resume, the next step receives this output as its "Previous Step Output" context — ensuring correct context propagation across interruptions.

The `prompt` field stores the user's task prompt so that `--resume` can continue with the same task. On resume, the checkpoint's prompt is used unless `--prompt` is explicitly provided (same override pattern as `--loop`).
