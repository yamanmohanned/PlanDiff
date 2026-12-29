# Agents working on PlanDiff

The same rules as `CLAUDE.md` apply to every agent (Claude, Codex or others).

## Ownership boundaries

| Area | Owns | Must not change without the orchestrator |
|---|---|---|
| Contracts | `crates/contracts`, `apps/desktop/src/contracts.ts` | Field names, enum values, schema version |
| Import | `crates/document-import` | Limits, error taxonomy |
| Registration | `crates/registration-engine` | Transform direction (original -> revised, pixel-index convention) |
| Raster diff | `crates/raster-diff` | Change record semantics, id derivation |
| Vector, text, fusion | `crates/vector-diff`, `crates/text-diff`, `crates/change-fusion` | Fusion precedence, merge distance, text normalisation rules |
| Pipeline and reports | `crates/application-core` | Report columns (`CSV_HEADER`) |
| Reports | `crates/report-engine` | Report columns, numbering (full-comparison numbers), validators must read every report back |
| Project file | `crates/project-format`, `docs/PROJECT_FORMAT.md` | `FORMAT_VERSION`, readers for every older format, save step order |
| Sheet matching | `crates/sheet-matching` | `ACCEPT`, `MARGIN`, `WHOLE_SHEET_ACCEPT` thresholds; never pair silently below them |
| Fixtures and metrics | `crates/synthetic-revisions`, `crates/evaluation` | Seed ranges of dev/holdout splits |
| Desktop | `apps/desktop` | Tauri capabilities and CSP (security review required) |

## Working protocol

1. Read `docs/PROGRESS.md` and the relevant specification.
2. State measurable acceptance criteria before coding.
3. Implement with tests; run them; fix failures; never skip or weaken tests.
4. Update the specification, `docs/DECISIONS.md` and `docs/PROGRESS.md`.
5. Commit in reviewable units on a feature branch.

Shared terminology: *original* and *revised* revision; *sheet*; *registration*
(original -> revised transform); *tolerance* (distance that absorbs presentation
noise); *significance* (minimum separation for a reported change); *coverage*
(area present in both sheets); *authoritative* (registration not unreliable).
