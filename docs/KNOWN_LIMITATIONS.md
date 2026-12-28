# Known limitations

## Accuracy

- **Synthetic evaluation only.** All accuracy numbers come from generated
  drawings. No real-world revision pairs have been evaluated yet; synthetic
  performance is not evidence of commercial readiness.
- **Small glyph edits in raster-only inputs.** At 150 DPI, single-character
  changes whose strokes stay within ~2.6 px of the old glyph (e.g. 8 -> 6 or
  8 -> 9 in ~2 mm text) can be missed when both inputs are images or scans. For
  vector PDFs, vector and text comparison catch them (100% on the M5 holdout).
  No OCR exists yet for scanned text.
- **Text split across records.** A renamed label whose changed letters are more
  than 14 px apart can appear as two records.
- **Move detection is a candidate only**, based on shape agreement; moves next
  to other edits are often reported as Modified.
- **No semantic labels.** PlanDiff reports added/removed/modified/moved
  candidates, not "door", "wall" or "dimension".
- **Tolerances are in pixels** at the comparison resolution and are not yet
  rescaled automatically when `render_dpi` changes.
- **Dark-background drawings** (blueprint negatives) are not supported by the
  ink extraction.

## Formats and scope

- DXF, SVG, DWG and IFC are not supported yet (DWG/IFC are future work pending
  licensing review). Multi-page PDFs are compared page by page; drawing-set and
  sheet matching are not implemented.
- Vector comparison does not yet compare layers (optional content), colours or
  dash patterns, and treats paper-coloured masking fills as geometry (they
  match when both revisions have them). Blocks/instances are flattened.
- Text comparison needs native text with Unicode mappings on both sides. Text
  converted to outlines on one side falls back to vector/raster evidence.
  Tokens are words; a phrase edit appears as one record listing the changed
  words. Text inside rotated sheets is supported via the registration
  transform; vertical writing mode is untested.
- Vector-only records ("found in native geometry only") can flag sub-pixel
  edits that are invisible at 150 DPI; reviewers may dismiss them.

## Workflow

- Projects save and reopen with review decisions (M8). Reopening rebuilds the
  evidence images from the embedded drawings, which takes as long as the
  original comparison (about 4.5 s for an A1 vector PDF).
- Projects embed the compared drawings, so a project is as large as its
  drawings. Project files are not encrypted; sharing a project shares the drawings.
- Autosave copies unsaved work every 20 s, so a crash can lose up to 20 s.
- No revision history browser or project-level diff between saves yet; the
  only earlier version kept is the `.bak` of the previous save.
- Report author is stored in the project but not yet printed (PDF/XLSX reports
  are pending). "Include dismissed changes" applies to CSV and JSON exports.
- Re-running a comparison that already has review decisions keeps the saved
  records; to re-check it with a newer engine, remove it and compare again.
- Exports: JSON and CSV only. PDF, XLSX, annotated PDF and snapshots are pending.
- Manual alignment is available in the CLI only, not in the UI.
- No magnifier, measurement tool, layer controls or ignore-region drawing in the
  UI yet; the engine supports ignore regions.

## Platform and release

- Built and visually checked on Linux (Xvfb, WebKitGTK). On Windows, CI has only
  compiled the app and produced unsigned NSIS/MSI bundles; **installation and
  runtime on Windows have not been verified**.
- No code signing, installer verification, updater, licensing or SBOM yet.
- Very large sheets (A0 at 300 DPI) are within import limits but rendering is a
  single full-resolution canvas image; tiling is pending (M7).
