# Testing Strategy

## Unit Tests

| Module | What's Tested |
|--------|---------------|
| `agent/` | Frontmatter parsing, missing fields, malformed YAML, prompt body extraction |
| `workflow/` | TOML parsing, step variant detection (agent vs hook), transition deserialization |
| `config/` | Config parsing, backend resolution, missing defaults |
| `validation/` | Each validation check in isolation using constructed test data |
| `engine/` | Signal parsing (last-match, no-match, exact-line-match) |
| `checkpoint/` | Round-trip serialize/deserialize, resume resolution |

## Integration Tests

Integration tests use a mock backend — a shell script that echoes predetermined output:

```bash
#!/usr/bin/env bash
# mock-backend.sh — reads stdin (prompt), emits a signal
cat > /dev/null  # consume stdin
echo "Thinking about it..."
echo "PASS"
```

This is configured as a custom backend in `config.toml`:

```toml
[backend]
name = "mock"

[backend.custom.mock]
command = "bash"
invariant_args = ["mock-backend.sh"]
```

Integration tests exercise:
- A full loop run from entry to `LOOP_COMPLETE`
- Retry behavior with a backend that emits invalid output on the first call
- Max iterations abort
- Max retries abort
- Checkpoint write and resume
- Hook step execution and transition
- Validation rejection of invalid configs

## No Mocking the Filesystem

Tests use `tempdir` with real `.smithers/` directory structures. This keeps tests honest — they exercise the same file I/O paths as production.
