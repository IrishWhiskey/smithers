# Task 09: Signal Parsing

## Status: Pending

## Description

Implement the last-match signal parsing algorithm that extracts a declared output signal from raw backend output.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)

## Design References

- DESIGN.md Section 7 (Signal Parsing)

## Deliverables

### 1. `src/engine/parse_signal.rs` — `parse_signal`

```rust
pub fn parse_signal(output: &str, valid_signals: &[&str]) -> Result<String, InvalidSignal>
```

Algorithm:
1. Iterate over `output.lines()` in reverse (last match wins)
2. For each line, trim whitespace
3. Check if the trimmed line exactly matches any signal in `valid_signals`
4. If found, return `Ok(signal.to_string())`
5. If no match after scanning all lines, return `Err(InvalidSignal { valid: ... })`

### 2. `InvalidSignal` error type

Either add to the error module or define locally:

```rust
pub struct InvalidSignal {
    pub valid: Vec<String>,
}
```

This may be a variant of an existing error type — decide based on how it integrates with `SmithersError`.

## Tests (unit, inline `#[cfg(test)]`)

- Signal on last line → found
- Signal in middle with text after → not found (only exact line match)
- Multiple signals in output → last one wins
- Signal mentioned in prose ("I considered PASS but...") then FAIL on last line → returns FAIL
- No signal in output → returns `InvalidSignal`
- Empty output → returns `InvalidSignal`
- Signal with leading/trailing whitespace on the line → found (trimmed)
- Signal as substring of a word (e.g., "PASSING") → not matched (exact match only)
- Case sensitivity: `PASS` does not match `pass`
- Multiple valid signals, output contains one → correct one returned

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(engine): implement last-match signal parsing'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.

## Notes

- **Last-match strategy**: Agents reason about signals before emitting one. A reviewer might write "I considered emitting PASS" before concluding with FAIL. Scanning from the bottom avoids false positives from reasoning text.
- **Case-sensitive**: `PASS` and `pass` are distinct. Convention is UPPER_SNAKE_CASE.
- **Exact line match**: The signal must appear on its own line after trimming. This prevents partial matches within prose.
