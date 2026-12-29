# PlanDiff by VELQOR

**Architectural Revision Intelligence. Every change. Clearly revealed.**

PlanDiff compares revisions of architectural and engineering drawings, finds the
changes that matter, suppresses presentation noise (resolution, rotation, shift,
line weight, scan artefacts), and gives reviewers a professional workspace to
confirm, dismiss, comment on and export every change.

Automated comparison supports professional review. It does not replace
engineering verification, and nothing in PlanDiff certifies structural safety
or code compliance.

## Status

Early development (milestones M0 to M5, M7 workspace tools and M8 of
`docs/IMPLEMENTATION_PLAN.md`; work is on stacked feature branches).
See `docs/PROGRESS.md` for the exact state, verified test results and next steps,
and `docs/BENCHMARKS.md` for measured accuracy.

What works today:

- Import of PDF (vector, scanned, mixed; rendered locally), PNG, JPEG and TIFF with
  size limits, magic-byte format detection and safe failure on damaged files.
- Automatic similarity registration (shift, rotation including quarter turns,
  scale/DPI) with measured residuals and an explicit reliability verdict, plus
  manual alignment from control points (in the app by picking two or more
  matching points, or in the CLI).
- Deterministic raster comparison with tolerance-based differencing, grouping,
  move candidates, coverage-aware reporting and evidence layers.
- For vector PDFs: native geometry comparison (insensitive to how the PDF was
  written) and native text comparison with exact before/after values, fused
  with the raster result into one traceable change list.
- A Tauri 2 desktop workspace: overlay, side-by-side, swipe, blink, original,
  revised, changes-only and heatmap views; change list, filters, search,
  review states and comments; a magnifier, a measuring tool (pixels, paper
  millimetres and real lengths at a drawing scale), ignore areas drawn on the
  sheet and two-point manual alignment, each re-running the comparison.
- Project files (one SQLite file with the drawings embedded, atomic save,
  backup and crash recovery) and validated PDF (including Arabic text), Excel,
  CSV and JSON reports with review history.
- Drawing sets: "Match sheets" pairs the sheets of two multi-page sets even when
  reordered, with sheets added or removed, and compares the pairs in one go.
- A CLI for inspection, comparison, sheet matching, synthetic fixtures and benchmarks.

Not built yet: DXF import, OCR for scanned text,
PDF layer controls, licensing, Windows installer verification. See `docs/KNOWN_LIMITATIONS.md`.

## Build and run

Requirements: Rust 1.80+, Node 20+, pnpm 10. On Linux the Tauri system
libraries (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `librsvg2-dev`).

```bash
# Engine tests (release mode keeps the image tests fast)
cargo test --release --workspace --exclude plandiff-desktop

# CLI
cargo run --release -p plandiff-cli -- synth --seed 7 --out /tmp/pd
cargo run --release -p plandiff-cli -- compare /tmp/pd/original.pdf /tmp/pd/revised.pdf --out /tmp/pd/result
cargo run --release -p plandiff-cli -- eval --split holdout --pairs 20

# Desktop app
cd apps/desktop
pnpm install
pnpm test          # TypeScript unit tests
pnpm tauri dev     # development window
pnpm tauri build   # production bundle (Windows: NSIS/MSI)
```

## Repository layout

| Path | Purpose |
|---|---|
| `crates/contracts` | Authoritative data contracts (change records, registration report, settings) |
| `crates/image-processing` | Ink extraction, exact distance transform, morphology, components, warping |
| `crates/document-import` | Format sniffing, PDF inspection and rendering, raster decoding, limits |
| `crates/registration-engine` | Fourier-Mellin coarse search and point-to-line ICP refinement |
| `crates/raster-diff` | Tolerance-based raster comparison, grouping, move candidates, layers |
| `crates/vector-diff` | Native PDF geometry comparison (centreline coverage) |
| `crates/text-diff` | Native PDF text comparison with exact before/after values |
| `crates/change-fusion` | Merges raster, vector and text evidence into one change list |
| `crates/application-core` | Pipeline orchestration, cancellation, report export |
| `crates/report-engine` | PDF and Excel reports and their validators, review history |
| `crates/sheet-matching` | Pairs the sheets of two drawing sets (sheet numbers, words, appearance, optimal assignment) |
| `crates/project-format` | `.plandiff` project file: SQLite, embedded documents, atomic save, integrity checks, migrations |
| `crates/synthetic-revisions` | Seeded floor-plan generator with exact ground truth (raster and PDF) |
| `crates/evaluation` | Benchmark scenarios and metrics |
| `crates/plandiff-cli` | `plandiff` command-line tool |
| `apps/desktop` | Tauri 2 + React + TypeScript workspace |
| `docs` | Requirements, architecture, specifications, ledger |
| `.claude/skills` | Repository-local engineering skills |

## License

Proprietary, (c) VELQOR. Third-party components are listed in
`docs/LICENSE_AUDIT.md`.
