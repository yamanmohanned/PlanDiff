# Progress ledger

Resume from here. Keep entries short and evidence-based.

## 2026-12-28: M0 to M4 first pass (branch `feature/m0-m4-foundation`)

**Starting revision:** empty repository (no commits on `main`).
**Environment:** cloud Linux container, Rust 1.100.1, Node 22.24, pnpm 10.28,
single Claude session (`claude-opus-5-5`), no model routing, no subagents.

### Implemented

- Contracts (`crates/contracts`): change records, registration report,
  settings, coverage, stable ids, schema v1; TS mirror in `apps/desktop/src/contracts.ts`.
- Import: magic-byte detection; PDF inspection (operator counts -> vector /
  raster / mixed / empty) and hayro rendering; PNG/JPEG/TIFF with DPI from
  pHYs/JFIF; limits; panic-guarded decoders.
- Registration: Fourier-Mellin + priors, point-to-line ICP pyramid, least-flexible
  model, metrics, verdict, control-point fitting.
- Raster diff: tolerance/significance differencing, grouping, move candidates,
  coverage-aware stats, evidence layers.
- Pipeline with cancel token and stage events; JSON/CSV export with validation.
- Synthetic generator (raster + vector PDF) with exact truth; evaluation harness;
  CLI `plandiff inspect|compare|synth|eval`.
- Tauri 2 desktop app: open/drop files, CLI file arguments, background
  comparison with progress and cancel, 8 view modes, change list, filters,
  search, keyboard review, inspector with review states and comments, export.
- Rayon-parallel primitives: A1 comparison 25.4 s -> 5.5 s.
- Docs listed in the brief, 4 repository skills, CI workflow (Linux + Windows).

### Verified results (this environment)

| Check | Command | Result |
|---|---|---|
| Rust tests | `cargo test --release --workspace --exclude plandiff-desktop` | 36 passed, 0 failed |
| TS tests | `cd apps/desktop && pnpm test` | 9 passed |
| Frontend build | `pnpm build` (tsc + vite) | OK |
| Native shell (Linux) | `cargo build --release -p plandiff-desktop --features tauri/custom-protocol` | OK |
| Real window | Xvfb + WebKitGTK, app launched with two synthetic PDFs | Comparison ran end to end; screenshots in `docs/images/` |
| Holdout benchmark | `plandiff eval --split holdout --pairs 20` | See `BENCHMARKS.md`: precision 99.1 to 100%, recall 97% (clean, transformed, quarter turn, vector PDF), 100% (crop), 93% (simulated scan); 0 false changes on 80 presentation-only pairs |

| GitHub CI run 52369350583 (commit cdffc55) | `.github/workflows/ci.yml` | All jobs passed: engine tests (Linux), desktop build (Ubuntu 24.04), desktop build **and unsigned NSIS/MSI bundling on `windows-latest`** (artifact `plandiff-windows-unsigned`, 12 MB, kept 7 days) |

**Not verified:** installing or running the Windows build (CI only compiled and
packaged it; no clean-machine install test), code signing (none), real-world
drawings (none available), A0/300 DPI performance.

### Decisions

See `DECISIONS.md` (point-to-line ICP, pixel-index convention, tolerance 1.5 /
significance 2.6, hayro, no OpenCV yet, review state in Rust).

### Known limitations

See `KNOWN_LIMITATIONS.md`. Most important: single-glyph edits in small text,
in-memory review state, no vector/text diff, no sheet matching, Windows unverified.

### Next actions (in order)

1. Install the unsigned Windows bundle on a clean Windows x64 machine and record
   the result (owner or a Windows test runner needed).
2. M5 text diff: extract native PDF text with positions (hayro-interpret text
   callbacks), diff strings per location, emit `TextChanged` /
   `DimensionAnnotationChanged`; re-run holdout (expect the dimension misses to close).
3. M8 persistence: SQLite project file (sources by hash, settings, registration,
   records, review history), atomic save, autosave, reopen test (scenario 13).
4. M3/M7 UI: manual control-point alignment, ignore-region drawing, magnifier,
   tiled rendering for A0.
5. M5 vector diff for vector PDFs and DXF; sheet matching for drawing sets
   (scenario 11).
6. Obtain licensed real-world revision pairs (owner input needed).

### Reproduce

```bash
cargo test --release --workspace --exclude plandiff-desktop
cargo run --release -p plandiff-cli -- eval --split holdout --pairs 20 --threads 4
cargo run --release -p plandiff-cli -- synth --seed 30001 --width 4967 --height 3508 --out /tmp/a1
cargo run --release -p plandiff-cli -- compare /tmp/a1/original.pdf /tmp/a1/revised.pdf --out /tmp/a1/out
cd apps/desktop && pnpm install && pnpm test && pnpm tauri dev
```
