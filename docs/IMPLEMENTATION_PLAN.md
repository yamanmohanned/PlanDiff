# Implementation plan

| Milestone | Scope | Acceptance criteria | State |
|---|---|---|---|
| M0 | Research, skills, agents, architecture, licences, acceptance criteria | Contracts compile; docs in `docs/`; skills registry with evidence | Done (concise) |
| M1 | Runnable desktop foundation, CI | `cargo build -p plandiff-desktop`, `pnpm build`, unit tests pass; CI workflow defined | Done on Linux; Windows CI defined, not yet observed |
| M2 | Import, page extraction, normalisation | PDF/PNG/JPEG/TIFF import; limits; malformed files fail safely (tests) | Done (DXF/SVG pending) |
| M3 | Registration + manual alignment | Median registration error <= 1.5 px on clean fixtures; quarter turns; unreliable pairs flagged | Done in engine; manual alignment UI pending |
| M4 | Raster comparison + first end-to-end workflow | Precision and recall >= 95% on clean holdout fixtures; zero false changes on presentation-only fixtures; usable desktop flow | See `BENCHMARKS.md` |
| M5 | Vector, text, change fusion | Vector-equivalent geometry yields no changes; numeric dimension changes preserved | Done for PDF (DXF, layers, OCR pending) |
| M6 | Optional semantic classification | Only if it beats rules on holdout | Not started |
| M7 | Workspace polish (magnifier, measurement, layers, manual registration UI) | Visual review of real windows | Magnifier, measuring, ignore areas and two-point manual alignment done (2026-12-29, branch `feature/m7-workspace-tools`); layer controls pending |
| M8 | Review workflow persistence, revision history, PDF/XLSX reports | Review decisions survive reopen; report validation tests | Part 1 done: versioned SQLite project, atomic save, backup, corruption detection, migration, autosave and crash recovery, reopen with decisions (scenarios 13, 14). Part 2 done: PDF and Excel reports validated against the records on every export, review history in the app and reports. Pending: annotated PDF, snapshots, history across drawing revisions |
| Sets | Drawing-set sheet matching (brief scenario 11) | Reordered, added and removed sheets paired or flagged | Done on synthetic sets (2026-12-29, branch `feature/sheet-matching`); real sets pending |
| M9 | Real-world validation, security, performance | Licensed real revision pairs; fuzzing; A0/A1 benchmarks | Not started |
| M10 | Windows packaging, licensing, docs, readiness | Clean Windows install verified; signed builds | Not started |
