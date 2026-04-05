# Task 12: `.smithers/` Directory Discovery

## Status: Pending

## Description

Implement the `find_smithers_dir` function that locates the `.smithers/` directory by walking up from the current working directory, similar to how `git` finds `.git/`.

## Dependencies

- Task 01 (Project Scaffolding)
- Task 02 (Error Types)

## Design References

- DESIGN.md Section 18 (`.smithers/` Directory Discovery)

## Deliverables

### 1. `src/config/find.rs` — `find_smithers_dir`

```rust
pub fn find_smithers_dir() -> Result<PathBuf, SmithersError>
```

Algorithm:
1. Start from `std::env::current_dir()`
2. Check if `dir.join(".smithers")` is a directory
3. If found, return `Ok(candidate)`
4. Call `dir.pop()` to move to parent
5. If `pop()` returns `false` (at filesystem root), return `Err(SmithersError::SmithersDirNotFound)`

The error message should tell the user to run `smithers init`.

## Tests (unit, inline `#[cfg(test)]`)

- Create a tempdir with `.smithers/` inside, set cwd, verify found
- Create a nested subdirectory, set cwd to it, verify `.smithers/` found in parent
- No `.smithers/` anywhere → returns `SmithersDirNotFound`
- `.smithers` exists as a file (not directory) → not matched, keeps walking

Note: Tests that modify `current_dir` may interfere with each other if run in parallel. Use `tempdir` and pass the starting path as a parameter to a testable inner function rather than relying on `current_dir()` directly.

Consider making the public API:
```rust
pub fn find_smithers_dir() -> Result<PathBuf, SmithersError>        // uses current_dir
fn find_smithers_dir_from(start: &Path) -> Result<PathBuf, SmithersError>  // testable
```

## Verification

1. `cargo test` — all tests pass
2. `cargo clippy` — no warnings
3. `cargo fmt --check` — formatted

## Commit

After all tests pass:

```
git add <changed files>
git commit -m 'feat(config): implement .smithers directory discovery'
git push
```

Follow [Conventional Commits](https://www.conventionalcommits.org/) format.
