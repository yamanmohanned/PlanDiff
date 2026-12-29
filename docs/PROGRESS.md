# Progress ledger

Resume from here. Keep entries short and evidence-based.

## 2026-12-29: PDF layers (branch `feature/pdf-layers`)

**Base:** `feature/sheet-matching` at c88ad5b. Started on Yaman's pick "PDF layers".

### Implemented

- `document-import/src/layers.rs`: `list_layers` (names, UTF-16 aware, and each
  file's default state) and `apply_layer_choices`, which appends an incremental
  update (new catalog, new layer configuration) to a copy of the bytes. The
  original bytes and SHA-256 stay the document's identity. Encrypted files are
  refused.
- `ComparisonSettings.layers` (name, visible); left out of stored settings when
  empty so earlier comparison ids do not change. `compare_bytes` renders and
  extracts lines and text from the layered copy; analysis notes name the layers
  turned off or on and any not in both files.
- `rerun_settings_with_layers` (trimmed, one per name, sorted); desktop command
  `comparison_layers`; `rerun_comparison` takes `layers`.
- Desktop: "Layers" tool (key Y): list with checkboxes, "revised only",
  "original only" and "differs" tags, find box for long lists, All on, File
  defaults, Compare again. Sources panel lists the choices.
- Reports: a PDF line per state and a "PDF layers" row in the Excel summary.

### Verified results

| Check | Result |
|---|---|
| `cargo test --release --workspace` | 110 passed, 0 failed (6 new) |
| `npx vitest run`, `tsc --noEmit` | 39 passed (6 new); no type errors |
| GitHub CI run 52565166075 (commit ba1c541) | All jobs passed: engine tests, Ubuntu desktop build, Windows desktop build and unsigned bundle |
| Real window on Linux (Xvfb), two A3 PDFs with 4 layers, furniture moved and a dimension added | 5 changes with all layers on; A-FURN off and Compare again: 1 change (the dimension), furniture gone from the sheet; File defaults and Compare again: back to 5 |

### Next actions

1. Real CAD-exported PDFs with layers (owner input needed).
2. Owner review of the stacked branches.

## 2026-12-29: First real plan; low-resolution and coloured images (branch `feature/sheet-matching`, continued)

Yaman had no real drawings and asked me to find some online. Public
government bid sets with revised sheets exist (for example State of Maine BGS
project 3159, Addendum 5), but this environment's network blocks downloads
from public sites, so they could not be used. Yaman then sent one real plan
image (500 x 500 px coloured villa plan from a public page).

### Found and fixed

- Light grey room fills sat at the ink threshold: under rotation and JPEG they
  broke into noise (16 to 28 false changes on unchanged content). Flat light
  tones are now paper in every ink mask (`ink_mask`, `FILL_MIN_TONE`,
  `FILL_FLATNESS`).
- Enlarged low-resolution images (`ImportedPage::enlargement`, 72 DPI read at
  150 DPI is 2.08x): raster settings scale with the enlargement and faint ink
  counts as present (`faint_ink_mask`, `compare_with`); the analysis notes say
  so. Threshold `LOW_RESOLUTION_ENLARGEMENT` = 1.3.
- `tests/realworld/` holds the scripts that make revised copies with known
  edits and score them; the image stays out of the public repository.

### Verified results

| Check | Result |
|---|---|
| Real plan, 5 cases (see BENCHMARKS.md) | Before: 16 to 28 false changes when rotated; after: 0 false, all 5 edits found in every case |
| `cargo test --release --workspace` | 104 passed, 0 failed (1 new) |
| Dev and holdout benchmarks | Precision and recall unchanged |
| GitHub CI run 52558855037 (commit 4b1473f) | All jobs passed: engine tests, Ubuntu desktop build, Windows desktop build and unsigned bundle |
| Real window on Linux (Xvfb) | Real plan vs its edited, rotated copy: 6 changes, all on the edits; the low-resolution note shows |

Trade-off, measured on six degraded synthetic pairs: false changes 208 to 5,
edits found 20/20 to 13/20 (missed single digits and letters about 5 px tall).

### Next actions

1. Real drawing sets (PDF) from the owner, or a network allowance for public bid sites.
2. Owner review of the stacked branches.

## 2026-12-29: Drawing-set sheet matching, scenario 11 (branch `feature/sheet-matching`)

**Base:** `feature/m7-workspace-tools` at 0d55591. Started on Yaman's pick
"sheet matching". Same environment and single model as below.

### Implemented

- `crates/sheet-matching` (`plandiff-sheets`): page fingerprints (sheet number
  from native text near the title block, words, paper size, 48 x 34 ink map
  with the set's shared parts removed); pair score from appearance (sharp and
  blurred correlation), shared words, sheet numbers (same +0.35, different
  -0.35) and paper size; Hungarian assignment over the whole set; second pass
  by whole-sheet appearance for leftovers (always "check"); notes for duplicate
  sheet numbers and sets without text.
- Synthetic set pairs (`generate_set_pair`, multi-page `to_pdf_set`); CLI
  `plandiff match-sets` and `plandiff synth-set`.
- Pipeline warns when the two compared pages carry different sheet numbers.
- Desktop: "Drawing sets" panel when a source has several pages: Match sheets
  (cancellable, progress), pair list with sheet numbers, evidence and "check"
  marks, Compare per pair or "Compare N" for all pairs not compared yet,
  Show for compared pairs, removed and new sheets listed.

### Verified results

| Check | Result |
|---|---|
| `cargo test --release --workspace` | 103 passed, 0 failed (10 new: 8 sheet matching incl. assignment vs brute force, 1 sheet-number warning) |
| `pnpm test` / `pnpm build` / `tsc` | 33 passed (3 new) / OK / OK |
| Benchmark, 20 synthetic set pairs of 10 sheets | 180/180 pairs right with and without native text; 40/40 removed and added sheets left unmatched; 400 pages in 2.0 s |
| Real window on Linux (Xvfb) | Opened an 8-sheet set pair; Match sheets found 7 pairs, 1 removed, 1 new (as generated); "Compare 7" ran all seven, each with the 3 changes the generator made; comparing page 1 with page 1 (different sheets) shows the sheet-number warning |
| GitHub CI run 52484932199 (commit eb59bc8) | All jobs passed: engine tests, Ubuntu desktop build, Windows desktop build and unsigned bundle |

Not verified: real drawing sets, Windows runtime.

### Next actions

1. Owner review of the seven stacked branches.
2. Real drawing sets for sheet matching and comparison (needs files from the owner).
3. PDF layer controls; tiled rendering for A0.

## 2026-12-29: M7 workspace tools (branch `feature/m7-workspace-tools`)

**Base:** `feature/arabic-pdf-reports` at c231f89. Started on Yaman's pick
"workspace tools". Same environment and single model as below.

### Implemented

- Viewer tools (`apps/desktop/src/viewer/tools.ts`, `components/ToolPanel.tsx`),
  keys V, M, L, I, A; Esc returns to Select; Space or the middle button pans:
  - Magnifier: circle at 2 to 16x drawn from the full-resolution layers in
    every view mode; Shift+scroll changes the zoom.
  - Measure: drag a line; pixels, paper mm from the sheet DPI, real length at a
    typed drawing scale (1:N, kept between sessions); Shift snaps to horizontal
    or vertical.
  - Ignore area: drag rectangles, click one to remove it, "Compare again".
  - Align: side-by-side view, click a point on the aligned original then the
    same point on the revised (magnifier shown while picking); preview of
    shift, rotation, scale and, with three or more pairs, the largest miss;
    "Compare with these points" and "Return to automatic alignment".
- Engine: `plandiff_core::rerun_settings` (clamps areas to the sheet, drops
  slivers and NaN; maps picked points back through the current alignment and
  fits the manual transform; refuses coincident points and scales outside
  0.2 to 5). `Project::add_rerun` replaces an unreviewed comparison, adds the new
  one after a reviewed one, returns the saved result for settings compared
  before.
- Desktop command `rerun_comparison` (cancellable, from the embedded drawings).
- Project list and alignment panel show "manual alignment" and ignore-area counts.
- Reports: PDF states manual alignment and ignored areas and hatches the areas
  on the sheet image; Excel Summary has "Alignment method" and "Ignore areas".

### Verified results

| Check | Result |
|---|---|
| `cargo test --release --workspace` | 93 passed, 0 failed (5 new: ignore areas in every analysis, manual alignment from points, re-run settings, re-run placement, report statements) |
| `pnpm test` / `pnpm build` / `tsc` | 30 passed (14 new) / OK / OK |
| Real window on Linux (Xvfb), demo pair | Magnifier, measure and ignore area work; drawing one ignore area over the removed wall gave 6 changes instead of 7 and replaced the unreviewed comparison; after confirming one change, two picked point pairs gave a manual-alignment comparison with the same 7 changes, added beside the reviewed one; PDF exported from the app states the ignore area |
| Measuring check | Grid A to B measured in the app: 395.1 px = 66.9 mm on paper = 6.690 m at 1:100; the generator's true distance is 6.683 m (0.1 % off, mouse placement at 44 % zoom) |
| GitHub CI run 52453124648 (commit 6a09137) | All jobs passed: engine tests, Ubuntu desktop build, Windows desktop build and unsigned bundle |
| Re-run timings (release, `/tmp/rerunbench`) | A1 vector pair (4966 x 3507 px): compare 5.0 s; with one ignore area 4.5 s (6 to 5 changes, none inside the area); manual alignment 3.9 s (same 6 changes). Demo pair: 0.74 / 0.77 / 0.40 s |

Not verified: Windows runtime. Clicks are as precise as one screen pixel at the
current zoom. The synthetic generator prints dimension labels at ten times the
real millimetres (a test-data quirk; it does not affect comparisons).

### Next actions

1. Owner review of the six stacked branches.
2. Sheet matching for multi-page sets (scenario 11).
3. PDF layer controls; tiled rendering for A0.
4. Optional: Noto Sans Arabic for a more refined Arabic typeface.

## 2026-12-29: Arabic and right-to-left text in PDF reports (branch `feature/arabic-pdf-reports`)

**Base:** `feature/m8-reports-history` at 2b02b8b. Started on Yaman's request
"Arabic text in PDFs". Same environment and single model as below.

### Implemented

- `report-engine/src/shaping.rs`: Unicode bidi (paragraph direction from the
  first strong character, isolates respected), rustybuzz shaping (Arabic
  joining, lam-alef, marks; optional Latin ligatures off), wrapping by shaped
  width.
- PDF report fonts: DejaVu Sans and Bold embedded as subsets (Type0, Identity-H,
  ToUnicode). Right-to-left text is right-aligned in its cell. Names, comments
  and file names are wrapped in Unicode isolates. Missing characters print as
  boxes and are counted in a note (replaces the "?" fallback).
- Validator: every page's extracted text must equal the text the records
  produce, before the existing row checks.
- Desktop: `dir="auto"` on comment, reviewer, search and project-name fields
  and on displayed comments, so Arabic types and reads right to left.

### Verified results

| Check | Result |
|---|---|
| `cargo test --release --workspace --exclude plandiff-desktop` | 88 passed, 0 failed (20 report tests, 10 new; font coverage tested for Arabic, Persian, Hebrew, Cyrillic, Greek and drawing symbols) |
| `pnpm test` / `pnpm build` | 16 passed / OK |
| Real window on Linux (Xvfb) | Typed an Arabic reviewer name and comment, exported the PDF from the app (validated before writing) |
| GitHub CI run 52447644617 (commit 78b41f8) | All jobs passed: engine tests, Ubuntu desktop build, Windows desktop build and unsigned bundle |
| Independent reader | poppler `pdftotext` returns the exact Arabic words and the number 6830 in place; `pdffonts` shows both fonts embedded, subset, with text maps; rendering in `docs/images/report-pdf-arabic.png` |
| Report timings (release) | A1 pair: PDF 255 ms (146 KB), validate 19 ms; demo pair with Arabic comments: PDF 33 ms (116 KB), validate 19 ms |
| Desktop binary | 27.2 MB (24.7 MB before; fonts add about 1.5 MB) |

Not verified: Windows runtime, Acrobat or Microsoft Edge text selection on
these PDFs (only poppler and our own extractor). Some Urdu letters are not in the font.

### Next actions

1. Owner review of the five stacked branches.
2. Optional: Noto Sans Arabic for a more refined Arabic typeface.
3. Sheet matching for multi-page sets (scenario 11).
4. M7 workspace polish; tiled rendering for A0.

## 2026-12-28 (late night): M8 part 2, reports and review history (branch `feature/m8-reports-history`)

**Base:** `feature/m8-project-persistence` at 4a51f7b. Started on Yaman's
request "Reports and history". Same environment and single model as below.

### Implemented

- `crates/report-engine` (`plandiff-report`): PDF report (A4 landscape: project,
  documents with SHA-256, alignment, summary by category and status, warnings,
  the revised sheet with numbered change markers, change table, review history,
  disclaimer) and Excel workbook (Summary, Changes, Review history sheets).
- Validators read every report back: PDF text through our own PDF extractor
  (rows matched by baseline), Excel through `calamine` (exact values).
- Desktop: PDF and Excel export buttons; every export (PDF, Excel, CSV, JSON)
  is validated before it is written and refused if the check fails; report
  author and "include dismissed changes" from the project settings; History
  tab (all decisions and comments, newest first, reviewer filter); times in
  the Inspector history.
- Fixed a layout bug where the wider toolbar pushed the right panel off screen.

### Verified results

| Check | Result |
|---|---|
| `cargo test --release --workspace --exclude plandiff-desktop` | 78 passed, 0 failed (10 new report tests) |
| `pnpm test` / `pnpm build` | 16 passed / OK |
| Real window on Linux (Xvfb) | Screenshots `docs/images/history-tab-linux.png`, `docs/images/report-pdf-changes-page.png`. History tab lists the saved project's decisions; PDF (47 KB) and Excel (9 KB) exported from the app, each validated before writing |
| GitHub CI run 52398750887 (commit a62b7a0) | All jobs passed: engine tests, Ubuntu desktop build, Windows desktop build and unsigned bundle |
| Independent readers | LibreOffice opened the app's PDF and converted the workbook to CSV with the same ids, statuses, coordinates and history |
| Report timings (release) | A1 pair, 6 changes: PDF 0.30 s incl. sheet image (80 KB), validate 6 ms; Excel 3 ms, validate 0.5 ms. Demo pair, 7 changes: PDF 24 ms (49 KB) |

Not verified: Windows runtime, Excel itself (only LibreOffice and calamine),
Arabic text in PDF (prints as `?` by design for now).

### Next actions

1. Owner review of the four stacked branches.
2. Embedded font with shaping for Arabic/RTL text in PDF reports.
3. Sheet matching for multi-page sets (scenario 11).
4. M7 workspace polish; tiled rendering for A0.

## 2026-12-28 (night): M8 part 1, project persistence (branch `feature/m8-project-persistence`)

**Base:** `feature/m5-vector-text-fusion` at 6071249. Started on Yaman's request
"Start saving projects". Same environment and single model as below.

### Implemented

- `crates/project-format` (`plandiff-project`): `.plandiff` SQLite project
  with embedded documents (SHA-256 verified), complete results (settings,
  registration, records, review history, engine and schema versions), report
  settings. Spec in `PROJECT_FORMAT.md`.
- Atomic save (temp file, fsync, read-back verification, `.bak`, rename);
  corruption detection (application id, `integrity_check`, per-row digests,
  references); backup fallback on open; newer formats refused without writing;
  schema-1 results upgraded with decisions intact.
- `application-core::compare_bytes` for in-memory and embedded documents.
- Desktop: New / Open / Save / Save as (Ctrl+N/O/S/Shift+S), project panel with
  comparison list, review progress and report settings, autosave every 20 s to
  a recovery folder, crash recovery dialog, Save / Don't save / Cancel on close,
  open `.plandiff` from the command line or by drag and drop, window title.
- Found and fixed: JSON floats did not round-trip exactly (enabled
  `serde_json/float_roundtrip`).

### Verified results

| Check | Result |
|---|---|
| `cargo test --release --workspace --exclude plandiff-desktop` | 68 passed, 0 failed (15 new persistence tests) |
| `pnpm test` / `pnpm build` | 14 passed / OK |
| Rebuilt evidence vs saved records (A1 and fixture) | Identical ids, categories and bounds |
| Real window on Linux (Xvfb) | Screenshot `docs/images/project-reopened-linux.png`. Compared, reviewed, saved; killed the process after autosave; restart offered recovery; recovered decisions; saved (`.bak` created, recovery removed); close with a pending change asked to save; reopened from the file argument with all decisions |
| GitHub CI run 52392949918 (commit 6b7df06) | All jobs passed: engine tests, Ubuntu desktop build, Windows desktop build and unsigned bundle |
| Save / open timings | A1 pair: 3 ms / under 1 ms; 20 A3 pairs (1 MB file): 10 ms / 2 ms; 2 x 60 MB documents: 859 ms / 364 ms. Reopen evidence rebuild for A1: 4.5 s. See `BENCHMARKS.md` |

Not verified: Windows runtime (save dialogs, file association, recovery folder
path on Windows), network drives, real-world drawings.

### Next actions

1. Owner review of the three stacked branches.
2. M8 part 2: revision history in the UI, PDF/XLSX reports using report settings.
3. Sheet matching for multi-page sets (scenario 11).
4. M7 workspace polish; tiled rendering for A0.

## 2026-12-28 (evening): M5 vector, text, fusion (branch `feature/m5-vector-text-fusion`)

**Base:** `feature/m0-m4-foundation` at bd788f6. Started on Yaman's request
"Start the next milestone". Same environment and single model as below.

### Implemented

- Native PDF extraction (`document-import/src/pdf_content.rs`): path segments
  with stroke widths (curves flattened) and glyphs with Unicode text, boxes,
  size and direction, in the same pixel frame as rendering.
- `crates/vector-diff`: centreline coverage comparison with an 8 px grid,
  width-only changes as presentation warnings.
- `crates/text-diff`: tokenisation, location matching via the registration
  transform, verbatim strings, numeric detection.
- `crates/change-fusion`: merges raster/vector/text evidence (text > vector >
  raster), keeps all sources, carries move links.
- `raster-diff::build_records` shared by raster and vector analyses.
- Contracts schema v2 (`evidence_methods`, `text`, `analysis`, vector/text
  settings; serde defaults keep v1 JSON readable). TS mirror updated.
- UI: before/after text panel, evidence list, "Analyses" panel, text search.
- Synthetic PDFs with native Helvetica text and an equivalent-geometry rewrite;
  new eval scenarios and an "Exact text" metric; holdout seeds moved to
  1,000,001+ to remove a dev/holdout seed overlap.

### Verified results

| Check | Result |
|---|---|
| `cargo test --release --workspace --exclude plandiff-desktop` | 53 passed, 0 failed |
| `pnpm test` / `pnpm build` | 9 passed / OK |
| Linux native build + real window (Xvfb) | Dimension change shown with before/after values (`docs/images/workspace-dimension-change-linux.png`) |
| Holdout (20 pairs per scenario) | Vector PDFs: recall 100%, 0 FP, 46/46 exact text values; rewritten-geometry PDFs: 0 changes; raster-only: recall 96 to 99%, all 12 misses single-digit edits. See `BENCHMARKS.md` |
| A1 vector PDF | 4.8 to 5.1 s total incl. 1.2 to 1.4 s vector/text/fusion; 866 MB peak |
| GitHub CI run 52384965795 (commit 416507c) | All jobs passed: engine tests, Ubuntu desktop build, Windows desktop build and unsigned bundle |

Not verified: Windows runtime/installation, real-world drawings, DXF, OCR.

### Next actions

1. Owner review of this branch (stacked on `feature/m0-m4-foundation`).
2. M8 persistence: SQLite project file with sources by hash, settings,
   registration, records and review history; reopen test (scenario 13).
3. Sheet matching for multi-page sets (scenario 11).
4. M7: manual alignment and ignore regions in the UI; tiled rendering for A0.
5. Vector: layers/optional content, colours and dash patterns; DXF import.
6. Real licensed revision pairs from the owner.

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
