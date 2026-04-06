# Key Design Decisions and Trade-offs

## Stdin for Prompt Delivery (not CLI args)

**Decision**: Pass the assembled prompt to the backend via stdin, not as a command-line argument.

**Why**: Prompts can be very large (multi-page agent instructions + previous step output). `ARG_MAX` on Linux is typically 2MB, but some systems are lower. Stdin has no practical limit and avoids shell escaping bugs.

**Trade-off**: Backends must read from stdin. Claude Code's `--print` flag reads from stdin by default, so this works. Future backends may need an adapter.

---

## Last-Match Signal Parsing (not first-match)

**Decision**: Scan output lines in reverse; the last signal occurrence wins.

**Why**: Agents reason about signals in their output. A reviewer might write "I'm not sure if I should emit PASS" before concluding with FAIL. First-match would extract the wrong signal.

**Trade-off**: If an agent accidentally emits a signal in a trailing comment after its intended signal, the wrong one wins. This is unlikely in practice — agents are instructed to end with the signal.

---

## Sequential Engine (no async concurrency in the loop)

**Decision**: Steps execute one at a time. No parallel step execution.

**Why**: The state machine is inherently sequential — each step's output feeds the next. Parallel execution would require fork/join semantics that the PRD explicitly excludes from v1.

**Trade-off**: Async (`tokio`) is still used for the backend invocation (streaming I/O from child processes). The engine loop itself is `async` but runs one step at a time.

---

## IndexMap for Ordered Transitions

**Decision**: Use `IndexMap` instead of `HashMap` for hook transitions.

**Why**: Hook exit-code-to-signal mapping depends on the declaration order of transition keys in the TOML file. `HashMap` does not preserve insertion order.

**Trade-off**: Adds a dependency (`indexmap`). The alternative — requiring explicit exit-code-to-signal mapping in the TOML — would complicate the format for the common two-transition case.

---

## No Feature Directory Cleanup

**Decision**: `smithers run` (without `--resume`) does not delete the `features/<name>/` directory before starting.

**Why**: Agents write working files (plans, notes, investigation docs) to the feature directory. Deleting these on a fresh run would destroy work the user might want to reference or that agents from the new run might benefit from.

**Trade-off**: Stale files from previous runs can accumulate. The user is expected to clean up manually if needed.

---

## Atomic Checkpoint Writes

**Decision**: Write checkpoints via write-to-temp-then-rename.

**Why**: If Smithers is killed (Ctrl-C, OOM, power loss) mid-write, a partially written checkpoint would corrupt resume. Rename is atomic on POSIX filesystems.

**Trade-off**: Slightly more code than a direct `fs::write`. Worth it for correctness.

---

## Checkpoint Stores Raw Step Output

**Decision**: Persist the raw stdout from the last completed step in the checkpoint alongside the signal name.

**Why**: On resume, the next step needs the previous step's output for correct context propagation. Without it, the resumed step would run with `last_output = None`, losing context. This makes resume seamless — the resumed step sees exactly the same input it would have received in an uninterrupted run.

**Trade-off**: Checkpoints can be large if a step produces verbose output (e.g., a full test suite). This is mitigated by the `max_output_bytes` config (default 50 KB), which truncates output in prompt assembly regardless of how much is stored in the checkpoint.

---

## Output Truncation in Prompts

**Decision**: Truncate previous step output to `max_output_bytes` (default 50 KB) when assembling agent prompts.

**Why**: A step that produces very large output (e.g., a verbose test suite) could consume the backend's entire context window, leaving no room for the agent's own instructions. Truncation is UTF-8 safe and appends a `[... output truncated ...]` marker.

**Trade-off**: Agents lose visibility into output beyond the limit. Set `max_output_bytes = 0` to disable. Agents that need full output should read from the filesystem.
