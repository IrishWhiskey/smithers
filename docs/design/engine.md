# Engine (State Machine Executor)

The engine is the core of Smithers. It is a sequential loop of steps — no concurrency *between* steps. A single step can still fan out internally: a parallel step runs multiple agent invocations concurrently before the loop advances to the next step (see [Parallel Step Execution](#parallel-step-execution) below).

## LOOP_COMPLETE

The PRD describes `LOOP_COMPLETE` as a magic string that agents emit directly in their output. This design refines that: `LOOP_COMPLETE` is a **transition target**, not a signal. Agents emit their declared signals (e.g., `PASS`), and the loop TOML maps those signals to `LOOP_COMPLETE` via the transitions table. This is more explicit — the agent doesn't need to know about loop control flow, and every completion path is visible in the loop definition. Signal parsing only accepts signals declared in the agent's `outputs` frontmatter.

---

## Execution Algorithm

```
fn run(workflow, config, feature, prompt, resume) -> Result<()>:
    install SIGINT handler (see Graceful Shutdown below)
    agents = load all agent files referenced by workflow
    backend_pool = resolve backends for each agent step
    create features/<feature>/ directory if it doesn't exist

    if resume:
        checkpoint = load checkpoint from features/<feature>/
            ?? return Err(CheckpointNotFound)
        if loop_name is provided and checkpoint.loop_name != loop_name:
            return Err(CheckpointLoopMismatch)
        step = resolve next step from checkpoint.last_signal
        iteration = checkpoint.iteration
    else:
        step = workflow.entry
        iteration = 0

    while iteration < workflow.max_iterations:
        iteration += 1

        match step.type:
            Agent =>
                retries = 0
                max_retries = step.max_retries.unwrap_or(config.max_retries)
                loop:  // retry loop
                    result = run_agent_step(step, agents, backend_pool)
                    match result:
                        Ok(sig) =>
                            write_checkpoint(feature, workflow, step, sig, iteration)
                            break
                        Err(InvalidSignal) if retries < max_retries =>
                            retries += 1
                            inject error context into prompt, retry
                        Err(BackendError) if retries < max_retries =>
                            retries += 1
                            retry (no prompt injection — backend didn't run)
                        Err(e) =>
                            return Err(abort with context)

            Hook =>
                result = run_hook_step(step)
                match result:
                    Ok(sig) =>
                        write_checkpoint(feature, workflow, step, sig, iteration)
                    Err(HookError::ProcessKilled) =>
                        return Err(abort — hook killed by signal)
                    Err(HookError::InsufficientTransitions) =>
                        return Err(abort — hook exited non-zero
                            but has no fail transition)

            Parallel =>
                // fans out concurrently within this single step; see
                // "Parallel Step Execution" below
                sig = run_parallel_step(step, agents, backend_pool)
                write_checkpoint(feature, workflow, step, sig, iteration)

        next = step.transitions[signal]
        if next == "LOOP_COMPLETE":
            return Ok(())
        step = workflow.steps[next]

    return Err(MaxIterationsExceeded)
```

The retry loop is agent-only. Hooks are deterministic and have no retry mechanism. A hook that exits non-zero follows its `fail` transition (via `signal_from_exit_status`). A hook killed by an OS signal or with insufficient transitions aborts the loop. The `Err` path for hooks covers only these fatal cases — a non-zero exit that maps to a valid transition is `Ok(signal)`, not an error.

**PRD deviation — hook retries**: The PRD's failure handling section states "When a step fails ... Smithers retries the step" which implies hooks are retried. This design does not retry hooks because they are deterministic — re-running the same script with the same input produces the same result. Retrying would waste time without changing the outcome. Only agent steps (which involve non-deterministic LLM output) benefit from retries.

---

## Agent Step Execution

1. **Context preamble**: The engine prepends a machine-generated preamble identifying the agent and its activation context (agent name, step name, incoming signal). See [Prompt Assembly](prompt-assembly.md)
2. **Assemble the prompt**:
   - Start with the context preamble followed by the agent's `prompt_body` (system prompt)
   - Append the user's task prompt under a `## Task` header (the `--prompt` flag value)
   - Append the `## Handoff` section with the feature directory path and instructions to read/write `handoff.md`
   - Append the output signal definitions from frontmatter (auto-generated section)
   - If this is a retry, append the retry context (what went wrong)
3. **Invoke the backend** via the `Backend` trait
4. **Parse the signal** from the captured output (see [Signal Parsing](signal-parsing.md))
5. Return the signal

### Auto-appended Signal Section

The engine generates this block and appends it to every agent prompt:

```
## Output Signals

You MUST end your response with exactly one of the following signals on its own line:

- PASS: The code meets all quality criteria and is ready to proceed.
- FAIL: Changes are needed. Explain what must be fixed.
```

This is generated from `Agent.outputs` and is the only way signals are communicated to the agent. Prompt authors never duplicate this information.

### File-Based Handoff

Inter-step context is file-based. The engine injects a `## Handoff` section into every agent prompt telling the agent to:

- Read `handoff.md` in the feature directory for context from the prior step (if it exists)
- Write a 3-5 sentence summary to `handoff.md` before emitting their signal

Raw stdout is never forwarded between steps. This keeps each agent's context window clean and avoids polluting it with verbose tool output, JSON streaming metadata, or full test logs.

---

## Hook Step Execution

1. Spawn the hook script as a child process via `tokio::process::Command`
2. Stdin is connected to `/dev/null` — hooks do not receive inter-step output on stdin
3. Tee stdout to the terminal and to a buffer (same approach as backend output streaming). Stderr is **inherited** (passed through to terminal, not captured) — identical to backend stderr handling
4. Wait for exit
5. Map exit status to signal via `signal_from_exit_status` (see [Hook Exit Codes](hook-exit-codes.md)):
   - Process killed by signal (no exit code) -> return `Err(HookError::ProcessKilled)`
   - Exit 0 -> `Ok(first key)` in `transitions` (by insertion order)
   - Non-zero -> `Ok(second key)` in `transitions`
   - Non-zero with < 2 transitions -> return `Err(HookError::InsufficientTransitions)`
6. Return the signal

Hooks do not have a retry mechanism — they are deterministic (see PRD deviation note above).

The hook's environment includes `SMITHERS_FEATURE_DIR`, set to the feature directory's absolute path, so a hook script can read or write artifacts there without the caller having to pass the path explicitly.

---

## Parallel Step Execution

A parallel step (`ParallelStep`, see [data-models.md](data-models.md#parallel-step)) runs one agent invocation per item in a JSON work queue instead of a single invocation per step iteration:

1. Read the queue file from the feature directory and extract the item array under `queue_field`.
2. If the queue is empty, skip straight to the first transition (conventionally `ALL_COMPLETE`) without invoking the backend.
3. Otherwise, process items in batches of `max_concurrent`. For each item in a batch:
   - Write the item to its own file (derived from `item_file`, e.g. `current_item_0.json`)
   - Assemble the prompt via the same [prompt assembly](prompt-assembly.md) path agent steps use, with the item context appended under the task prompt
   - Invoke the backend with `invoke_quiet(..., quiet = true, ...)` — output is captured but not echoed, since concurrent agents would otherwise interleave raw output on stdout
4. Await the batch via `FuturesUnordered` so each invocation reports success or failure as soon as it finishes, rather than waiting for the slowest one.
5. A failed invocation is retried up to `max_retries` (falling back to `Config.max_retries`) before being counted as failed.
6. After each batch, write `<feature_dir>/parallel_status.json` with `total`, `succeeded`, `failed`, `remaining`, and `percent`.
7. Once every item has settled, return the first signal defined in the step's `transitions` — regardless of how many items failed. Per-item failures are visible in `parallel_status.json`, not propagated as a step error.

Like hook steps, parallel steps have no outer retry — retries happen per item, inside the step.

---

## Graceful Shutdown (SIGINT / Ctrl-C)

When the user presses Ctrl-C, Smithers must shut down cleanly rather than retrying the killed step. Without explicit handling, a SIGINT would kill the child process, causing `invoke()` to return `BackendError::ProcessKilled`, which the retry logic would re-attempt — the opposite of what the user wants.

**Implementation**:

1. Install a SIGINT handler at engine startup using `tokio::signal::ctrl_c()` or a shared `AtomicBool` flag
2. After each child process completes, check the shutdown flag before proceeding
3. If the flag is set:
   - Write a checkpoint for the last successfully completed step (if any)
   - Return `Err(SmithersError::Interrupted)`
4. The child process itself receives SIGINT directly (it shares the process group) — Smithers does not need to forward the signal

The key insight is that SIGINT is checked **between steps**, not mid-invocation. The current child process is allowed to die naturally (the OS delivers SIGINT to the process group). Smithers then observes the `ProcessKilled` error, checks the shutdown flag, and exits instead of retrying.
