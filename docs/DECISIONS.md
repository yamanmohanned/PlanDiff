# Decisions

| Date | Decision | Why | Alternatives considered |
|---|---|---|---|
| 2026-12-28 | Rust workspace + Tauri 2 + React/TS, canvas 2D viewer | Brief's preferred stack; canvas avoids DOM-per-entity; 2D canvas is enough for raster layers at M4 | PixiJS/WebGL (deferred to M7 for tiling of A0 sheets) |
| 2026-12-28 | hayro for PDF rasterisation | Pure Rust, permissive licence, no native packaging, `forbid(unsafe_code)` | PDFium (native binary distribution), MuPDF (AGPL), Poppler (GPL) |
| 2026-12-28 | No OpenCV yet | Needed primitives (EDT, components, FFT, ICP) are small and testable in Rust; avoids native packaging on Windows | opencv-rust (revisit for OCR/feature detectors) |
| 2026-12-28 | Similarity transforms only; least-flexible selection | Drawing presentation differences are rigid + uniform scale; flexible models can hide real changes | Affine/homography (only for photographed sources, future) |
| 2026-12-28 | Point-to-line ICP with Sobel normals and polarity | Trimmed point-to-point ICP locked onto wrong offsets for rotated sheets (quarter-turn reliability 67%) | Feature matching (ORB/SIFT): weak on line drawings with repetitive structure |
| 2026-12-28 | Pixel-index convention for all transforms | Removes 0.5 px ambiguity; quarter-turn truth was 1 px off before the fix | Pixel-centre convention |
| 2026-12-28 | Tolerance 1.5 px + significance 2.6 px at 150 DPI | 2.5 px tolerance missed single-digit edits; 1.5 px alone flagged rotation slivers; significance removes slivers | Morphological opening (deletes thin lines) |
| 2026-12-28 | Review decisions mutate the Rust record; UI shows returned copy | Exports must equal what the reviewer saw | UI-side state (risk of divergence) |
| 2026-12-28 | Comparison results kept in memory only at M4 (superseded by the M8 project file) | Project format (SQLite, migrations, autosave) is M8 | JSON sidecar (would become a second format) |
| 2026-12-28 | Dev/holdout splits by seed range (1+, 10001+) | Prevents leakage of related variants | Random split |
| 2026-12-28 | Vector comparison as centreline point-set coverage, not entity matching | Invariant to serialisation (order, direction, splits, rect vs lines) by construction; reuses raster grouping/classification | Entity-level Hausdorff matching with R-tree (needed later for layer/property diffs per entity) |
| 2026-12-28 | Text comparison on native PDF text only, no OCR | Exact strings, no OCR licensing/accuracy risk; OCR only if real scans need it | Tesseract/ONNX OCR (deferred) |
| 2026-12-28 | Fusion precedence text > vector > raster, union-find on 6 px proximity | Most exact evidence decides category; every source stays traceable in `evidence_methods` | Per-analysis lists shown separately (confusing, duplicates) |
| 2026-12-28 | Schema v2: `evidence_methods`, `text`, `analysis`, vector/text settings; new fields have serde defaults | Backward-compatible reading of v1 JSON | Separate evidence table (premature before project format) |
| 2026-12-28 | Holdout seeds moved to 1,000,001+ | Old holdout base 10,001 overlapped the dev seeds of the last dev scenario (drawing seeds shared across splits) | Keep and document (rejected: leakage) |
| 2026-12-28 | Raster significance stays 2.6 px | Dev sweep: 2.2 px gave no recall gain; 2.0 px produced 239 false changes on DPI-only pairs and 1141 on transformed pairs | Lower significance for compact regions (not justified by data) |
| 2026-12-28 | Project file is one SQLite database (`rusqlite`, bundled SQLite) with the documents embedded | Single file the user can move or email; the brief asks for SQLite; embedded bytes make reopen independent of the original paths and let checksums prove the evidence matches | Zip of JSON + files (no transactional writes); references to external paths (break when files move) |
| 2026-12-28 | Store each comparison as its complete result JSON plus a SHA-256 digest, not one row per change | One authoritative serialisation shared with JSON reports; the digest detects any edit or damage; change counts per comparison are small | Normalised change table (two sources of truth until reports read from it) |
| 2026-12-28 | Evidence rasters are rebuilt on reopen, not stored | Rasters are large and deterministic; rebuilt records are checked against the saved ones and the user is told of any difference | Store PNG layers (10 to 100 MB per A1 comparison) |
| 2026-12-28 | Save = temp file, read-back verification, `.bak` copy, atomic rename | A crash or full disk at any step leaves the previous file; read-back catches a bad write before it replaces good work | In-place SQLite transaction (a damaged file is still possible on some file systems and network drives) |
| 2026-12-28 | Autosave to a recovery folder, never over the user's file | The user decides when their file changes; crash recovery still loses at most 20 s | Autosave in place (surprising, and overwrites the backup) |
| 2026-12-28 | Re-running a reviewed comparison keeps the saved records | Approvals are never dropped or silently moved to new records | Merge by record id (risky after engine changes) |
| 2026-12-28 | `serde_json` with `float_roundtrip` | Without it, saved geometry read back differed in the last digit (found by the round-trip test) | Accept 1e-15 drift (would break exact reopen checks) |
