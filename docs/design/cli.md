# CLI Design

Built with `clap` derive macros.

```rust
#[derive(Parser)]
#[command(name = "smithers")]
enum Cli {
    /// Scaffold a new .smithers/ directory with agents and loop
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

The `init` command writes a complete, runnable example so the user can `smithers run` immediately after init. If a `.smithers/` directory already exists, init returns `SmithersError::AlreadyInitialized`.

All scaffold content is embedded in the binary via `include_str!()` macros pointing to `examples/scaffold/`.

### Generated Files

**`.smithers/config.toml`**
```toml
[backend]
name = "claude"
model = "opus"

[backend.params]
effort = "high"

# Global default for agent step retries (overridable per-step in loop TOML)
max_retries = 5
```

**`.smithers/agents/`** — Five agents for a design-implement-review workflow:
- `designer.md` — Produces a software design document
- `design_reviewer.md` — Reviews the design and approves or requests revisions
- `developer.md` — Implements the feature using TDD
- `code_reviewer.md` — Reviews code changes and approves or requests fixes
- `documenter.md` — Updates project documentation

**`.smithers/loops/simple.toml`** — A multi-step workflow:
```
designer → design_reviewer → developer → reviewer → documenter → LOOP_COMPLETE
                 ↓                          ↓
              designer                   developer
           (on NEEDS_REVISION)        (on NEEDS_FIXES)
```

**`.smithers/hooks/`** — Empty directory (placeholder for user-created hooks).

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
| 2 | Loop aborted (max iterations exceeded, max retries exhausted, or no transition defined for signal) |
| 3 | Other runtime error (backend crash, I/O failure, `.smithers/` not found, etc.) |

Distinct exit codes let callers (scripts, CI) handle each case differently.
