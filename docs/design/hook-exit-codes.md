# Hook Exit Code Mapping

The PRD specifies that exit code 0 maps to the first transition key and non-zero maps to the second. This relies on insertion order of TOML keys.

## Implementation

`HookStep.transitions` is deserialized into an `IndexMap<String, String>`, which preserves TOML key order. The mapping is:

```rust
fn signal_from_exit_status(
    status: ExitStatus,
    transitions: &IndexMap<String, String>,
) -> Result<String> {
    let code = status.code()
        .ok_or(HookError::ProcessKilled)?;
    let keys: Vec<&String> = transitions.keys().collect();
    match (code, keys.len()) {
        (0, n) if n >= 1 => Ok(keys[0].clone()),
        (_, n) if n >= 2 => Ok(keys[1].clone()),
        _ => Err(HookError::InsufficientTransitions),
    }
}
```

The function takes `ExitStatus` rather than a bare `i32` so the killed-by-signal case (`code()` returns `None`) is handled explicitly.

**Convention**: hook transitions should be declared as `PASS` first, `FAIL` second. Validation rejects hook steps with fewer than two transitions (check #12) because a single-transition hook would crash at runtime if the hook exits non-zero.
