# Task 11: Prompt Assembly

## Status: Pending

## Description

Implement the prompt assembly logic that builds the full prompt sent to a backend, combining the agent's prompt body, previous step output, auto-generated signal section, and optional retry context.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 04 (Agent — `Agent` struct with `outputs` and `prompt_body`)

## Design References

- DESIGN.md Section 6.2 (Agent Step Execution — prompt assembly)
- DESIGN.md Section 7 (Retry Prompt Injection)
- DESIGN.md Section 14 (Prompt Assembly — Full Picture)

## Deliverables

### 1. `src/engine/prompt.rs` — `assemble_prompt`

```rust
pub fn assemble_prompt(
    agent: &Agent,
    last_output: Option<&str>,
    retry_context: Option<&str>,
) -> String
```

Assembly order:

1. **Agent prompt body** — `agent.prompt_body`
2. **Previous step output** (if `last_output` is `Some` and non-empty):
   ```
   ## Previous Step Output

   <raw stdout from the previous step>
   ```
   If `last_output` is `None` or empty, omit this section entirely (no empty header).
3. **Output signal definitions** (always appended):
   ```
   ## Output Signals

   You MUST end your response with exactly one of the following signals on its own line:

   - SIGNAL_NAME: description
   - SIGNAL_NAME: description
   ```
   Generated from `agent.outputs` (`IndexMap` — order preserved).
4. **Retry context** (if `retry_context` is `Some`):
   ```
   ## Retry Required

   Your previous response did not contain a valid output signal.
   You MUST end your response with exactly one of the following signals on its own line:

   - SIGNAL_NAME
   - SIGNAL_NAME

   Do not include any text after the signal line.
   ```

## Tests (unit, inline `#[cfg(test)]`)

- Assemble with no previous output and no retry — verify only body + signals section
- Assemble with previous output — verify `## Previous Step Output` section present
- Assemble with empty previous output (`Some("")`) — verify section is omitted
- Assemble with retry context — verify `## Retry Required` section appended
- Verify signal order matches `IndexMap` declaration order
- Assemble with all sections — verify correct ordering (body, prev output, signals, retry)

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(engine): implement prompt assembly for agent steps'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.
