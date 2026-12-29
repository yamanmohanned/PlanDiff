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

## Low-resolution and coloured images

- Light colour fills (tones lighter than mid-grey that are flat over about
  1 mm) are treated as paper, not ink. A change that only adds, removes or
  recolours such a fill is not reported by the raster comparison (vector PDFs
  still compare the fill's outline).
- Images that the importer enlarges by 1.3 times or more (for example a
  72 DPI web image read at 150 DPI) are compared with coarser settings: the
  significance distance and minimum region grow with the enlargement, the
  matching tolerance with its 0.75 power, and faint ink counts as present. The
  app says so in the analysis notes. Measured on six degraded synthetic pairs:
  5 false changes and 13 of 20 edits found (208 false changes and 20 of 20
  found without this handling); the missed edits were single digits and
  letters about 5 px tall. On the real 500 px villa plan: no false changes and
  all edits found. A low-resolution image is not a substitute for the drawing.
- Images without resolution metadata are taken at their own pixel size; the
  low-resolution handling then only applies through the alignment scale.

## Formats and scope

- DXF, SVG, DWG and IFC are not supported yet (DWG/IFC are future work pending
  licensing review). Multi-page PDFs are compared page by page; "Match sheets"
  pairs the sheets of two sets first.
- Sheet matching was measured on synthetic sets only (generated floor plans,
  each sheet clearly different). Real sets with many near-identical sheets
  (typical floors, details) and outlined or scanned text rely on appearance
  alone and are more likely to be marked "check" or paired wrongly; pairs found
  only by whole-sheet appearance are always marked "check". A removed sheet and
  an added sheet that look alike can be paired as one revised sheet (marked
  "check"). Sheet numbers are read from native PDF text only (no OCR), and the
  number format is letters, optional separator, digits (A-101, S2.01, M101).
- Comparison names in the project list show file names and pages, not sheet
  numbers.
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
- Review history covers decisions and comments per comparison (History tab and
  reports). There is no history of drawing revisions across a series (A, B, C)
  and no diff between project saves; the only earlier save kept is the `.bak`.
- "Include dismissed changes" applies to every export; change numbers in a
  report stay those of the full comparison.
- Re-running a comparison that already has review decisions keeps the saved
  records; to re-check it with a newer engine, remove it and compare again.
- Exports: PDF report, Excel workbook, CSV and JSON. Annotated copies of the
  original PDF and image snapshots are pending.
- The PDF report embeds DejaVu Sans (subset), which covers Latin, Greek,
  Cyrillic, Arabic and Hebrew; Arabic is shaped (joined forms, lam-alef) and
  laid out right to left. Scripts outside the font (for example Chinese,
  Japanese, Korean, Devanagari) print as empty boxes, and the report says how
  many characters were affected. Persian letters are covered (tested); some
  Urdu letters are not. The Excel, CSV and JSON exports keep the exact text.
- DejaVu Sans is a plain sans-serif; Arabic in it is legible but less refined
  than a dedicated Arabic typeface such as Noto Sans Arabic.
- The PDF sheet image is the overlay at up to 2400 px on its longer side; it
  is for orientation, not for measuring. It is included only when the
  comparison's drawings are loaded in the app.
- Report times are printed in UTC.
- Workspace tools (magnifier, measuring, ignore areas, manual alignment) are in
  the app. Points and measuring ends land where the mouse is, so their accuracy
  is one screen pixel at the current zoom (2.3 sheet px at 44%); zoom in for
  precise work. The magnifier shows detail but does not refine a click.
- Measured lengths are exact only as far as the sheet resolution is known: PDFs
  and images that record their DPI give paper millimetres; other images give
  pixels only. Real lengths assume the drawing scale typed by the reviewer and
  a sheet printed at 100%; check one known dimension first.
- Ignore areas are rectangles on the revised sheet. A change that only partly
  overlaps an area is still reported from its part outside the area.
- Manual alignment fits shift, rotation and uniform scale (similarity) to the
  picked pairs; it cannot correct skew, perspective or uneven stretching of a
  scanned sheet. With three or more pairs the largest miss is shown before the
  re-run.
- Changing ignore areas or the alignment compares the drawings again (same time
  as a comparison: about 4 to 5 s for an A1 vector PDF). An unreviewed
  comparison is replaced; a reviewed one is kept and the new result is added
  after it, so decisions are never moved onto different records.
- PDF layers (optional content groups) are turned on or off for the whole
  file by name. Visibility rules that depend on several layers at once
  (/VE expressions and /OCMD with /AnyOff or /AllOn policies), layers nested
  in the file's layer tree and layer locks are not offered separately.
- Layers cannot be changed in encrypted PDFs; the comparison then uses the
  file's own default layers and says why.
- The layer update was checked on files with classic cross-reference tables and
  with cross-reference streams made here; not yet on real CAD exports (none
  were available).

## Platform and release

- Built and visually checked on Linux (Xvfb, WebKitGTK). On Windows, CI has only
  compiled the app and produced unsigned NSIS/MSI bundles; **installation and
  runtime on Windows have not been verified**.
- No code signing, installer verification, updater, licensing or SBOM yet.
- Very large sheets (A0 at 300 DPI) are within import limits but rendering is a
  single full-resolution canvas image; tiling is pending (M7).
