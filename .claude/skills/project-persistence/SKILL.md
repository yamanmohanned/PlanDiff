---
name: project-persistence
description: Use when changing the PlanDiff project file (crates/project-format), the result schema, save/open/autosave/recovery in the desktop app, or anything that must survive reopening a project.
---

# Project persistence

Spec: `docs/PROJECT_FORMAT.md`. Tests: `crates/project-format/src/tests.rs`.

## Rules

- The stored `ComparisonResult` is authoritative. Reopen rebuilds evidence
  rasters from the embedded documents and compares records; it never replaces
  saved records or moves review decisions.
- Any change to a serialised field of `contracts` bumps `SCHEMA_VERSION` and
  needs a `schema_N_results_are_upgraded...` style test: write an old-shaped
  result into a project, open it, check decisions survive and the note appears.
- Any change to the database layout bumps `FORMAT_VERSION`, adds a
  `read_vN` reader and keeps every older reader. Never edit an old reader.
- Saves go temp file -> fsync -> read back with `open_file` -> `.bak` copy ->
  rename. Keep `save_with_hook` steps in sync with the real steps so failure
  injection covers each one.
- Opening never writes. Refuse newer versions before reading anything else.
- Floats must round-trip exactly: the workspace enables `serde_json`'s
  `float_roundtrip`. Without it, saved coordinates came back 1 ulp off and the
  round-trip test failed. Do not remove the feature.
- Project files are untrusted: read-only connection, `trusted_schema = OFF`,
  application id first, checksums on every row, size limits.

## Checks before calling persistence work done

1. `cargo test --release -p plandiff-project` (all 15+ pass).
2. Desktop: compare, review, save, kill the process after an autosave,
   restart, recover, save, close with a pending change (prompt appears),
   reopen from the file argument and confirm decisions.
