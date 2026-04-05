# Smithers Design

This directory contains the architectural design for Smithers, a lightweight Rust CLI orchestrator that runs AI agent CLIs in structured state-machine loops.

For product requirements, see the [PRD](../PRD.md).

## Documents

| Document | Description |
|:---------|:------------|
| [Architecture](architecture.md) | Goals, crate structure, module layout, and dependencies |
| [Data Models](data-models.md) | Config, Agent, Workflow, and Checkpoint structs |
| [Backend](backend.md) | Backend trait, output format negotiation, and Claude Code implementation |
| [Engine](engine.md) | State machine executor, agent/hook step execution, and graceful shutdown |
| [Signal Parsing](signal-parsing.md) | Last-match signal extraction and retry prompt injection |
| [Hook Exit Codes](hook-exit-codes.md) | Exit code to signal mapping using ordered transitions |
| [Prompt Assembly](prompt-assembly.md) | How the engine constructs the full prompt sent to backends |
| [Validation](validation.md) | Pre-run validation checks (fail fast) |
| [Checkpoint](checkpoint.md) | Atomic checkpoint writes and resume logic |
| [CLI](cli.md) | CLI argument parsing, `smithers init`, and exit codes |
| [Agent Parsing](agent-parsing.md) | YAML frontmatter parsing for agent `.md` files |
| [Error Types](error-types.md) | `thiserror`-based error hierarchy |
| [Testing](testing.md) | Unit and integration testing strategy |
| [Decisions](decisions.md) | Key design decisions, trade-offs, and rationale |
| [Lifecycle](lifecycle.md) | End-to-end execution lifecycle and future extension points |
