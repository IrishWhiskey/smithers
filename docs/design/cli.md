# CLI Design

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
        /// Task prompt describing what needs to be done
        #[arg(long)]
        prompt: Option<String>,
        /// Resume from last checkpoint
        #[arg(long, default_value_t = false)]
        resume: bool,
    },
}
```

Notes:
- `--loop <name>` resolves to the file `.smithers/loops/<name>.toml`. The name is a bare identifier, not a path.
- `--prompt <text>` is the user's task description — what actually needs to be done. The agent `.md` file body serves as the system prompt (defining agent role and behavior), while `--prompt` provides the specific task. This separation makes agents reusable across different tasks.
- Both `loop_name` and `prompt` are `Option<String>` because `--resume` can infer them from the checkpoint. If neither the flag nor `--resume` is provided, this is caught as a CLI-level error before validation runs (clap cannot express this constraint declaratively, so it requires manual checking in `main.rs`).
- `#[arg(long = "loop")]` is required — without the explicit rename, clap would derive the flag as `--loop-name`.

---

## `smithers init` Scaffold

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

## Exit Codes

| Code | Meaning |
|------|---------|
| 0 | Loop completed successfully (`LOOP_COMPLETE` reached) |
| 1 | Pre-run validation failed (includes missing config, checkpoint-not-found on resume, stale checkpoint) |
| 2 | Loop aborted (max iterations or max retries exceeded) |
| 3 | Runtime error (backend crash, I/O failure, `.smithers/` not found, etc.) |

Distinct exit codes let callers (scripts, CI) handle each case differently.
