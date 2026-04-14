# Key Design Decisions and Trade-offs

## Stdin for Prompt Delivery (not CLI args)

**Decision**: Pass the assembled prompt to the backend via stdin, not as a command-line argument.

**Why**: Prompts can be very large (multi-page agent instructions). `ARG_MAX` on Linux is typically 2MB, but some systems are lower. Stdin has no practical limit and avoids shell escaping bugs.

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

## File-Based Handoff Between Steps

**Decision**: Use file-based handoff (`handoff.md`) instead of forwarding raw stdout between steps.

**Why**: Raw stdout forwarding pollutes the receiving agent's context with JSON noise, tool call logs, and verbose output. Research across the ecosystem (Anthropic, GSD, Goose Town) consistently shows that file-based handoff with agent self-summarization produces better results by keeping context windows clean. Each agent writes a 3-5 sentence summary to `handoff.md` in the feature directory; the next agent reads it.

**Trade-off**: Agents must comply with the handoff convention (read/write `handoff.md`). If an agent ignores the instruction, the next agent loses context. This is mitigated by the engine injecting the handoff instructions into every prompt automatically.
