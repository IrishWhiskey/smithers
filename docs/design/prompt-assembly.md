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
│  ## Handoff                                     │
│                                                 │
│  Your feature directory is `<path>`.            │
│  - Before starting: read handoff.md for context │
│  - Before signaling: write a 3-5 sentence       │
│    summary to handoff.md                        │
├─────────────────────────────────────────────────┤
│  ## Response Style       (only if caveman set)  │
│                                                 │
│  <level-specific compression directive +        │
│   signal-preservation guard>                    │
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

## Handoff

Inter-step context uses a file-based handoff convention. The engine injects a `## Handoff` section into every agent prompt with:

- The feature directory path (`.smithers/features/<feature-name>/`)
- Instructions to read `handoff.md` for context from the prior step (if it exists)
- Instructions to write a 3-5 sentence summary to `handoff.md` before emitting their signal

Raw stdout is never forwarded between steps. This keeps each agent's context window clean and avoids the noise problem of passing verbose tool output, JSON streaming metadata, or full test logs between steps.

## Response Style (caveman)

When the reserved `caveman` key is set in `[backend.params]` (globally or per-step), the engine injects a `## Response Style` section immediately before `## Output Signals`. The section contains a level-specific compression directive (six levels: `lite`, `full`, `ultra`, `wenyan-lite`, `wenyan-full`, `wenyan-ultra`) plus a shared signal-preservation guard instructing the agent that signals and code blocks must appear verbatim.

Placement right before the signal list is deliberate: LLMs weight recency, so the style instruction lands next to the signal definitions it must respect. Because `caveman` is a reserved config key consumed by the engine, it is stripped before backend invocation and never appears in backend argv. See `docs/design/backend.md` for the config convention and the full list of valid values.

## Design Notes

The engine owns prompt assembly. Agents are never responsible for knowing how to format their own signal output — the engine injects that knowledge. Similarly, the handoff convention is engine-injected — agent `.md` files do not need to include handoff instructions.
