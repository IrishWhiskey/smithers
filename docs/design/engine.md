# Engine (State Machine Executor)

The engine is the core of Smithers. It is a sequential loop — no concurrency within a run.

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
        last_output = Some(checkpoint.last_output)
    else:
        step = workflow.entry
        iteration = 0
        last_output = None

    while iteration < workflow.max_iterations:
        iteration += 1

        match step.type:
            Agent =>
                retries = 0
                max_retries = step.max_retries.unwrap_or(config.max_retries)
                loop:  // retry loop
                    result = run_agent_step(step, agents, last_output, backend_pool)
                    match result:
                        Ok(sig) =>
                            write_checkpoint(feature, workflow, step, sig, output, iteration)
                            last_output = captured output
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
                result = run_hook_step(step, last_output)
                match result:
                    Ok(sig) =>
                        write_checkpoint(feature, workflow, step, sig, output, iteration)
                        last_output = captured output
                    Err(HookError::ProcessKilled) =>
                        return Err(abort — hook killed by signal)
                    Err(HookError::InsufficientTransitions) =>
                        return Err(abort — hook exited non-zero
                            but has no fail transition)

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
   - If `last_output` is `Some(text)` **and** `text` is non-empty, append it under a `## Previous Step Output` header, truncated to `max_output_bytes`. If `last_output` is `None` or empty, omit this section entirely
   - Append the output signal definitions from frontmatter (auto-generated section)
   - If this is a retry, append the retry context (what went wrong)
3. **Invoke the backend** via the `Backend` trait
4. **Parse the signal** from the captured output (see [Signal Parsing](signal-parsing.md))
5. Return the signal and captured output

### Auto-appended Signal Section

The engine generates this block and appends it to every agent prompt:

```
## Output Signals

You MUST end your response with exactly one of the following signals on its own line:

- PASS: The code meets all quality criteria and is ready to proceed.
- FAIL: Changes are needed. Explain what must be fixed.
```

This is generated from `Agent.outputs` and is the only way signals are communicated to the agent. Prompt authors never duplicate this information.

### Output Truncation

The previous step's output is truncated to `config.max_output_bytes` (default 50 KB) to prevent prompt-too-long errors. Truncation is UTF-8 safe (cuts at the nearest character boundary) and appends a `[... output truncated ...]` marker. Set `max_output_bytes = 0` to disable truncation.

---

## Hook Step Execution

1. Spawn the hook script as a child process via `tokio::process::Command`
2. If `last_output` is `Some(text)` and non-empty, pipe it to the hook's **stdin**. Otherwise, stdin is connected to `/dev/null`
3. Tee stdout to the terminal and to a buffer (same approach as backend output streaming). Stderr is **inherited** (passed through to terminal, not captured) — identical to backend stderr handling
4. Wait for exit
5. Map exit status to signal via `signal_from_exit_status` (see [Hook Exit Codes](hook-exit-codes.md)):
   - Process killed by signal (no exit code) -> return `Err(HookError::ProcessKilled)`
   - Exit 0 -> `Ok(first key)` in `transitions` (by insertion order)
   - Non-zero -> `Ok(second key)` in `transitions`
   - Non-zero with < 2 transitions -> return `Err(HookError::InsufficientTransitions)`
6. Return the signal and captured stdout

Hooks do not have a retry mechanism — they are deterministic (see PRD deviation note above).

---

## `last_output` Propagation

The output of each step (the full captured stdout) is carried forward as `last_output` and made available to the next step. For agent steps, it is injected into the prompt. For hook steps, it is piped to stdin. This creates a natural data pipeline through the state machine without requiring shared memory or files.

On resume, `last_output` is restored from the checkpoint — the checkpoint stores the raw stdout from the last completed step. This ensures correct context propagation across interruptions.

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
