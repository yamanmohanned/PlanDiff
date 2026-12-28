# Known limitations

## Accuracy

- **Synthetic evaluation only.** All accuracy numbers come from generated
  drawings. No real-world revision pairs have been evaluated yet; synthetic
  performance is not evidence of commercial readiness.
- **Small glyph edits.** At 150 DPI, single-character changes whose strokes stay
  within ~2.6 px of the old glyph (e.g. 8 -> 6 or 8 -> 9 in ~2 mm text) can be
  missed. Text comparison (M5) or a higher `render_dpi` is the remedy.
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
- Vector and native-text comparison are not implemented; vector PDFs are
  rasterised.

## Workflow

- Review decisions and comments live in memory; there is no project file,
  autosave or recovery yet (M8). Closing the app loses review state unless a
  JSON/CSV export was written.
- Exports: JSON and CSV only. PDF, XLSX, annotated PDF and snapshots are pending.
- Manual alignment is available in the CLI only, not in the UI.
- No magnifier, measurement tool, layer controls or ignore-region drawing in the
  UI yet; the engine supports ignore regions.

## Platform and release

- Built and visually checked on Linux (Xvfb, WebKitGTK) only. **Windows has not
  been verified**; a CI job for Windows is defined but its results are not
  part of this ledger unless recorded in `PROGRESS.md`.
- No code signing, installer verification, updater, licensing or SBOM yet.
- Very large sheets (A0 at 300 DPI) are within import limits but rendering is a
  single full-resolution canvas image; tiling is pending (M7).
