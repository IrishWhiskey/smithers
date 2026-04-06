# Signal Parsing

Signal parsing extracts a declared output signal from the raw backend output. Parsing is **format-aware** — the strategy depends on the output format negotiated with the backend.

## Format-Aware Dispatch

```
fn parse_signal(output: &str, valid_signals: &[&str], format: OutputFormat) -> Result<String, InvalidSignal>
```

| Format | Strategy |
|--------|----------|
| **TEXT** | Scan lines in reverse (last match wins) — see algorithm below |
| **JSON** | Try to parse as JSON and extract a `signal` field; fall back to TEXT scanning if missing or invalid |
| **ACP** | Parse stream-json lines, extract text from assistant message content blocks, then scan with TEXT strategy |

For ACP format, non-JSON lines in the output are treated as plain text (supporting mixed output). All extracted text is buffered, then scanned with the TEXT algorithm.

## TEXT Algorithm

```
fn parse_signal_text(output: &str, valid_signals: &[&str]) -> Result<String, InvalidSignal>:
    // Scan lines in reverse (last match wins)
    for line in output.lines().rev():
        trimmed = line.trim()
        for signal in valid_signals:
            if trimmed == signal:
                return Ok(signal)

    return Err(InvalidSignal { valid: valid_signals })
```

## Design Decision: Last-Match Strategy

Agents frequently reason about signals before producing a final answer. For example, a reviewer might write "I considered emitting PASS, but there are issues" before concluding with FAIL. Scanning from the bottom avoids false positives from reasoning text.

The signal must appear on its own line (after trimming whitespace). This prevents partial matches within prose.

## Signal Case Sensitivity

Signal matching is **case-sensitive** — `PASS` and `pass` are distinct signals. The convention is **UPPER_SNAKE_CASE** for all signal names (e.g., `PASS`, `FAIL`, `LOOP_COMPLETE`, `NEEDS_REVIEW`). This makes signals visually distinct from prose in agent output and reduces false-positive matches.

Note: the PRD examples use lowercase signals (`pass`, `fail`, `complete`). This design standardizes on uppercase. Agent authors and loop TOML files must use the same case consistently — validation check #6 enforces exact match between transition keys and declared agent outputs.

## Retry Prompt Injection

When signal parsing fails, the retry prompt appends:

```
## Retry Required

Your previous response did not contain a valid output signal.
You MUST end your response with exactly one of the following signals on its own line:

- PASS
- FAIL

Do not include any text after the signal line.
```

This is explicit and directive — it tells the agent exactly what went wrong and what to do differently.
