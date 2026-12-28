# Agent and model registry

## What actually ran (session of 2026-12-28)

| Role | Executed by | Model | Notes |
|---|---|---|---|
| Orchestrator, architecture, all implementation, review | One Claude session (Claude Code in a cloud Linux container) | `claude-opus-5-5` | Single model for every task |
| Specialist subagents | None | n/a | Not used in this session |

**Model routing was not available**: this session cannot switch models per
task, so the brief's Opus/Sonnet/Haiku routing was **not** performed. No claim
is made that different models were invoked. Specialisation was emulated with
explicit task contracts (specifications in `docs/`), ownership boundaries
(`AGENTS.md`) and staged self-review against measured tests and benchmarks.

## Intended routing when the environment supports it

| Work | Preferred model class |
|---|---|
| Architecture, registration, geometry, numerical correctness, security, final acceptance | Strongest reasoning model (Opus class) |
| Feature implementation, UI, integration, tests, refactoring | Implementation model (Sonnet class) |
| File organisation, routine docs, fixture preparation | Efficient model (Haiku class) |

## Independent review

Critical subsystems (registration, raster diff, import security) were reviewed
only by the same session plus automated tests and benchmarks. An independent
human or second-agent review is still required before M10.
