# Smithers v1 — Implementation Plan

## Overview

17 tasks covering the full v1 implementation from project scaffolding to integration tests. Tasks are ordered by dependency — each task lists its prerequisites. Multiple tasks at the same dependency layer can be worked on in parallel.

## Dependency Graph

```
Layer 0 (foundation):
  01-project-scaffolding

Layer 1 (error types):
  02-error-types ──────────────────────────── depends on: 01

Layer 2 (data models — parallelizable):
  03-config-parsing ───────────────────────── depends on: 01, 02
  04-agent-parsing ────────────────────────── depends on: 01, 02
  05-workflow-parsing ─────────────────────── depends on: 01, 02
  06-checkpoint ───────────────────────────── depends on: 01, 02

Layer 3 (core logic — parallelizable):
  07-backend-trait ────────────────────────── depends on: 01, 02, 03
  09-signal-parsing ───────────────────────── depends on: 01, 02
  10-hook-exit-code-mapping ───────────────── depends on: 01, 02
  11-prompt-assembly ──────────────────────── depends on: 01, 04
  12-smithers-dir-discovery ───────────────── depends on: 01, 02

Layer 4 (backend implementation):
  08-claude-code-backend ──────────────────── depends on: 01, 02, 03, 07

Layer 5 (validation):
  13-validation ───────────────────────────── depends on: 02, 03, 04, 05, 06

Layer 6 (engine):
  14-engine ───────────────────────────────── depends on: 02-13 (all prior)

Layer 7 (CLI + init — parallelizable):
  15-cli ──────────────────────────────────── depends on: 03, 05, 12, 13, 14
  16-init-command ─────────────────────────── depends on: 01, 02, 15

Layer 8 (integration tests):
  17-integration-tests ────────────────────── depends on: all (01-16)
```

## Task List

| # | Task | Module(s) | Layer |
|---|------|-----------|-------|
| 01 | [Project Scaffolding](01-project-scaffolding.md) | all | 0 |
| 02 | [Error Types](02-error-types.md) | `error/` | 1 |
| 03 | [Config Parsing](03-config-parsing.md) | `config/` | 2 |
| 04 | [Agent Parsing](04-agent-parsing.md) | `agent/` | 2 |
| 05 | [Workflow Parsing](05-workflow-parsing.md) | `workflow/` | 2 |
| 06 | [Checkpoint](06-checkpoint.md) | `checkpoint/` | 2 |
| 07 | [Backend Trait](07-backend-trait.md) | `backend/` | 3 |
| 08 | [Claude Code Backend](08-claude-code-backend.md) | `backend/claude_code/` | 4 |
| 09 | [Signal Parsing](09-signal-parsing.md) | `engine/` | 3 |
| 10 | [Hook Exit Code Mapping](10-hook-exit-code-mapping.md) | `engine/` | 3 |
| 11 | [Prompt Assembly](11-prompt-assembly.md) | `engine/` | 3 |
| 12 | [`.smithers/` Dir Discovery](12-smithers-dir-discovery.md) | `config/` | 3 |
| 13 | [Pre-run Validation](13-validation.md) | `validation/` | 5 |
| 14 | [Engine](14-engine.md) | `engine/` | 6 |
| 15 | [CLI](15-cli.md) | `main.rs`, `lib.rs` | 7 |
| 16 | [`smithers init`](16-init-command.md) | `init/` | 7 |
| 17 | [Integration Tests](17-integration-tests.md) | `tests/` | 8 |

## Workflow per Task

Every task follows the same workflow:

1. Implement the deliverables
2. Write unit tests (inline `#[cfg(test)]` or in `tests/`)
3. Run `cargo test` — all tests must pass
4. Run `cargo clippy` — no warnings
5. Run `cargo fmt --check` — code is formatted
6. Commit with [Conventional Commits](https://www.conventionalcommits.org/): `type(scope): description`
7. Push to remote

## Parallelization Opportunities

Tasks within the same layer can be developed concurrently (e.g., in separate worktrees):

- **Layer 2**: Tasks 03, 04, 05, 06 are independent data model parsers
- **Layer 3**: Tasks 07, 09, 10, 11, 12 are independent core logic modules
- **Layer 7**: Tasks 15, 16 can be worked on simultaneously once the engine is done
