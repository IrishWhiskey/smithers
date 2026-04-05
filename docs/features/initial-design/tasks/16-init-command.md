# Task 16: `smithers init` Command

## Status: Pending

## Description

Implement the `smithers init` command that scaffolds a `.smithers/` directory with example config, agent, loop, hook, and `.gitignore` files.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)
- Task 15 (CLI — `Init` variant wired up)

## Design References

- DESIGN.md Section 15 (`smithers init` Scaffold)
- PRD: `smithers init` section

## Deliverables

### 1. `src/init/scaffold.rs` — `init`

```rust
pub fn init(target_dir: &Path) -> Result<(), SmithersError>
```

1. Check if `.smithers/` already exists at `target_dir` — if so, return an error (don't silently overwrite)
2. Create the directory tree:
   ```
   .smithers/
     config.toml
     agents/
       example.md
     loops/
       example.toml
     hooks/
       example.sh        # must be marked executable
     .gitignore
   ```
3. Write each file with the exact content from DESIGN.md Section 15

### 2. Generated File Contents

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

### 3. Mark Hook Executable

On Unix, set the executable permission on `example.sh`:
```rust
#[cfg(unix)]
{
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(hook_path, fs::Permissions::from_mode(0o755))?;
}
```

### 4. `src/init/mod.rs`

Re-export `init`.

## Tests (unit/integration, using `tempdir`)

- `init` in an empty directory → all files created with correct content
- `init` when `.smithers/` already exists → error returned
- Verify `example.sh` is executable (Unix only)
- Verify `.gitignore` contains `features/`
- Verify generated config parses correctly (round-trip through `load_config`)
- Verify generated agent parses correctly (round-trip through `parse_agent`)
- Verify generated loop parses correctly (round-trip through `load_workflow`)

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(init): implement smithers init scaffolding command'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.
