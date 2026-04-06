# Prompt Assembly

This section shows the complete prompt that an agent backend receives, assembled from its parts.

```
┌─────────────────────────────────────────────────┐
│  Context preamble          (machine-generated)  │
│                                                 │
│  You are the **reviewer** agent, activated on   │
│  step **reviewer**.                             │
│  The previous step emitted signal **DONE** to   │
│  activate you.                                  │
├─────────────────────────────────────────────────┤
│  Agent prompt body (system prompt from .md)     │
│                                                 │
│  # Instructions                                 │
│  You are a code reviewer. Review the changes... │
├─────────────────────────────────────────────────┤
│  ## Task                                        │
│                                                 │
│  <user's --prompt text>                         │
├─────────────────────────────────────────────────┤
│  ## Previous Step Output               (if any) │
│                                                 │
│  <raw stdout from the previous step>            │
│  (truncated to max_output_bytes if too large)   │
├─────────────────────────────────────────────────┤
│  ## Output Signals                              │
│                                                 │
│  You MUST end your response with exactly one    │
│  of the following signals on its own line:      │
│                                                 │
│  - PASS: The code meets all quality criteria... │
│  - FAIL: Changes are needed...                  │
├─────────────────────────────────────────────────┤
│  ## Retry Required              (only on retry) │
│                                                 │
│  Your previous response did not contain a       │
│  valid output signal...                         │
└─────────────────────────────────────────────────┘
```

## Context Preamble

The engine prepends a machine-generated preamble before the agent's own prompt body. This tells the agent its identity within the workflow and why it was activated:

```
You are the **developer** agent, activated on step **developer**.
The previous step emitted signal **NEEDS_FIXES** to activate you.
```

The incoming signal line is omitted for the entry step (which has no predecessor). This framing is placed first so the agent reads its purpose before its own instructions.

## Task Prompt

The `--prompt` flag provides the **task prompt** — what the user actually wants done. This separation makes agents reusable: the same "code reviewer" agent can review different features by changing only the `--prompt`.

## Output Truncation

The previous step's output is truncated to `max_output_bytes` (configured in `config.toml`, default 50 KB). Output exceeding this limit is cut at the nearest UTF-8 character boundary and a `[... output truncated ...]` marker is appended. Set `max_output_bytes = 0` to disable truncation and include the full output.

This prevents a step that produces very large output (e.g., a verbose test suite) from consuming the backend's entire context window.

## Design Notes

The engine owns prompt assembly. Agents are never responsible for knowing how to format their own signal output — the engine injects that knowledge.
