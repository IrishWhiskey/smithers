# Prompt Assembly

This section shows the complete prompt that an agent backend receives, assembled from its parts.

```
┌─────────────────────────────────────────────────┐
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

The agent `.md` file body serves as the **system prompt** — it defines the agent's role, behavior, and instructions. The `--prompt` flag provides the **task prompt** — what the user actually wants done. This separation makes agents reusable: the same "code reviewer" agent can review different features by changing only the `--prompt`.

The engine owns prompt assembly. Agents are never responsible for knowing how to format their own signal output — the engine injects that knowledge.

**Note on `last_output` size**: The previous step's output is included in full. A step that produces very large output (e.g., a verbose test suite) could consume a significant portion of the backend's context window. For v1 this is accepted — the user controls output volume through their agents and hooks. A future version may introduce truncation or a configurable size cap.
