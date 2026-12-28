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
| 2026-12-28 | Comparison results kept in memory only at M4 | Project format (SQLite, migrations, autosave) is M8 | JSON sidecar (would become a second format) |
| 2026-12-28 | Dev/holdout splits by seed range (1+, 10001+) | Prevents leakage of related variants | Random split |
