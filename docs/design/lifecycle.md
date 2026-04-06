# Execution Lifecycle

## End-to-End

```
$ smithers run --loop tdd --feature add-auth --prompt "Add OAuth login"

1. Parse CLI args
2. Locate .smithers/ directory (walk up from cwd)
3. Load .smithers/config.toml
4. Load .smithers/loops/tdd.toml
5. Load all referenced agent .md files
6. Run pre-run validation
   ├── errors found → print all, exit 1
   └── clean (maybe warnings) → continue
7. Create .smithers/features/add-auth/ if needed
8. Enter engine loop at entry step
   ├── For each step:
   │   ├── Assemble prompt
   │   ├── Invoke backend / run hook
   │   ├── Parse signal
   │   ├── Write checkpoint
   │   └── Follow transition
   ├── On LOOP_COMPLETE → exit 0
   ├── On max_iterations → exit 2
   └── On max_retries exhausted → exit 2
```

## `.smithers/` Directory Discovery

Smithers looks for `.smithers/` starting from the current working directory and walking up parent directories (like `git` finds `.git/`). This allows running `smithers` from any subdirectory of a project.

```rust
fn find_smithers_dir() -> Result<PathBuf, SmithersError> {
    let mut dir = std::env::current_dir()?;
    loop {
        let candidate = dir.join(".smithers");
        if candidate.is_dir() {
            return Ok(candidate);
        }
        if !dir.pop() {
            return Err(SmithersError::SmithersDirNotFound);
        }
    }
}
```

The walk stops at the filesystem root. If no `.smithers/` is found, the error message should tell the user to run `smithers init`.

---

## Future Extension Points

These are not part of v1 but the design accommodates them without refactoring:

- **New backends**: Implement the `Backend` trait in a new file within `src/backend/` and register it in the backend factory. The engine is backend-agnostic.
- **`smithers validate` command**: Call `validation::validate()` and exit. The validation module is already decoupled from the engine.
- **Cost tracking**: ACP-format backends already return structured metadata. Wrap the `Backend` trait in a decorator that extracts token/cost data. The engine doesn't need to change.
