# Pre-run Validation

Validation runs as a distinct phase before the engine starts. It collects all errors and reports them together rather than failing on the first one.

## Validation Checks

| # | Check | Severity |
|---|-------|----------|
| 1 | `config.toml` exists and parses | Error |
| 2 | Loop TOML file exists and parses | Error |
| 3 | `entry` step exists in the loop | Error |
| 4 | All agent `.md` files exist and parse (valid frontmatter, at least one output) | Error |
| 5 | All hook scripts exist and are executable (`+x`) | Error |
| 6 | Every agent step transition key matches a declared output in the agent's frontmatter | Error |
| 7 | Every declared agent output has a corresponding transition entry (no unhandled signals) | Error |
| 8 | Every transition target is either `LOOP_COMPLETE` or a step defined in the loop | Error |
| 9 | Default backend is defined in config | Error |
| 10 | Every per-step `backend` override references a backend defined in config | Error |
| 11 | Backend CLI is found in `PATH` (for default and all referenced per-step backends) | Error |
| 12 | Hook steps have at least 2 transitions | Error |
| 13 | No step is named `LOOP_COMPLETE` (reserved as a transition target) | Error |
| 14 | Steps unreachable from `entry` (not a transition target and not `entry`) | Warning |
| 15 | On `--resume`: checkpoint file exists for the given feature | Error |
| 16 | On `--resume`: checkpoint's `loop_name` matches `--loop` argument (if provided) | Error |
| 17 | On `--resume`: checkpoint's `current_step` and its transition target exist in the current loop | Error |
| 18 | Per-step `limit.max_passes` is greater than zero | Error |
| 19 | Per-step `limit.overflow` does not target the same step (would instantly re-overflow) | Error |
| 20 | Per-step `limit.overflow` resolves to a defined step or `LOOP_COMPLETE` | Error |
| 21 | No cycle exists in the `limit.overflow`-only graph (would hang the engine once all caps are hit) | Error |

## Implementation

```rust
struct ValidationResult {
    errors: Vec<ValidationError>,
    warnings: Vec<ValidationWarning>,
}

fn validate(config: &Config, workflow: &Workflow, smithers_dir: &Path, checkpoint: Option<&Checkpoint>) -> ValidationResult
```

Errors are fatal — `smithers run` exits non-zero. Warnings are printed but execution proceeds.

## Graph Reachability (Check #15)

Build an adjacency set from all transitions **and `limit.overflow` targets**. Walk from `entry`, collecting visited steps. Any step not visited is unreachable. This is a simple BFS/DFS — no need for a graph library. Overflow targets are enqueued alongside transition targets so a step reachable only via another step's overflow is not falsely flagged.
