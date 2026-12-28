# Comparison specification

Implementation: `crates/raster-diff`. Settings: `ComparisonSettings` in
`crates/contracts`. All distances are in pixels of the comparison raster
(default 150 DPI, so 1 px = 0.169 mm on paper).

## Inputs

Original raster A, revised raster B, registration transform T (A -> B), settings.

## Algorithm

1. Warp A into B's frame with T (bilinear). Coverage = pixels whose pre-image lies
   inside A, eroded by 2 px; user ignore regions are removed from coverage.
2. Ink masks: a pixel is ink when it is at least `ink_contrast` (60) grey levels
   darker than the local paper tone (max over 16 px tiles, 3x3 tile max,
   bilinear). Handles paper discolouration and dense hatching.
3. Exact Euclidean distance transforms of both ink masks (Felzenszwalb).
4. Candidate added pixel: revised ink, inside coverage, farther than
   `tolerance_px` (1.5) from aligned original ink. Candidate removed pixel: the
   converse. Distance-based tolerance absorbs anti-aliasing, resampling and
   line-weight changes up to 1.5 px per side without erasing thin lines.
5. Speck removal (scan noise): drop 8-connected components below 4 px. No
   morphological opening, which would delete 1 px lines.
6. Grouping: change pixels within `group_distance_px` (14) belong to one region
   (disk dilation by half the distance, then components).
7. Region filters: total change pixels >= `min_region_pixels` (16) **and**
   maximum separation >= `significance_px` (2.6). Regions failing significance
   are thin slivers caused by presentation; they are counted in
   `coverage.suppressed_sliver_regions`, never silently lost.
8. Classification: only added -> Added; only removed -> Removed; both ->
   MovedCandidate when the removed pixels, shifted by the centroid difference,
   land within 1.5 px of the added pixels for >= 60% (and sizes agree within
   0.6x), else Modified. Separate Removed/Added regions of similar size and
   shape (>= 70% agreement, within 25% of the sheet size) are both marked
   MovedCandidate and linked through `related_ids`.
9. Records: stable id (SHA-256 of both source hashes, sheet, rounded bounds,
   category), bounds in revised and original frames, measurements (added and
   removed pixels, mean separation, displacement), heuristic confidence,
   uncertainty notes (near coverage edge, near tolerance, registration not
   reliable). Sorted top-to-bottom in 64 px bands, then left-to-right.

## Guarantees and limits

- Self-comparison produces zero changes (identity fast path, tested).
- Content outside common coverage is reported only as coverage statistics and a
  warning, never as Added or Removed (tested with 25% crop).
- When registration quality is Unreliable the result is non-authoritative and
  the UI shows a banner.
- When more than 30% of drawing content differs, a sheet-mismatch warning is
  added.
- Known limit: glyph changes whose strokes stay within ~2.6 px of the old glyph
  (e.g. 8 -> 6 in 2 mm text at 150 DPI) can be missed. Text comparison (M5) and
  higher render DPI address this.

## Evidence layers

Aligned original, revised, overlay (common grey, added green, removed red,
uncompared area tinted), changes-only (transparent background), heatmap
(separation-coded). Raw candidate masks are kept alongside filtered masks.

## Vector comparison (M5)

Implementation: `crates/vector-diff`; geometry from
`plandiff_import::extract_page_content` (hayro interpreter, no rendering).

1. Runs when both sources are PDFs with vector geometry (`vector_compare`).
   Stroked paths become centreline segments with stroke width; filled paths
   become their boundary edges. Curves are flattened at 0.1 px. Glyphs are not
   geometry (they go to text comparison).
2. Original segments are mapped with the registration transform.
3. Every segment is sampled every 0.5 px. A sample is unchanged when a segment
   of the other revision passes within `vector_tolerance_px` (0.6 px at 150 DPI,
   about 0.1 mm on paper). Lookup uses an 8 px uniform grid.
4. Uncovered samples inside common coverage become added/removed pixels with
   their exact centreline separation, then go through the same grouping and
   classification as raster (`raster_diff::build_records`) with minimum region
   3 px of centreline and significance max(1.6 x tolerance, 1.0 px).
5. Stroke-width differences on unchanged geometry (every coincident segment
   differs by > max(0.25 px, 20%)) are presentation-only: reported as a sheet
   warning when they span >= 40 px, never as changes. Width differences within
   12 px of a real change are ignored (junction artefacts).

Equivalence guarantees (tested): entity order, reversed directions, split
segments, rectangles drawn as four lines and reversed arcs produce no changes.

## Text comparison (M5)

Implementation: `crates/text-diff`.

1. Runs when both PDFs carry native text with Unicode mappings
   (`text_compare`). If only one side has text (text converted to outlines),
   text comparison is skipped with a note; raster and vector still see it.
2. Glyphs are grouped into tokens: same show-text run or a gap below 1.2 em,
   same baseline (within 0.3 em), same direction and size. Spaces end tokens.
3. Original tokens are mapped with the registration transform. Identical text
   within half an em is unchanged; different text overlapping by > 30% (and of
   similar size) is a change; the rest is added or removed text.
4. Strings are kept verbatim. Only whitespace runs are collapsed for
   comparison; decimal points, signs, separators, units and symbols are
   meaningful (`-0.150` vs `0.150`, `2.50` vs `250`, `3.5` vs `3,5` all differ;
   tested).
5. A token is numeric when it has digits and only sign, decimal, separator,
   fraction, feet/inch and unit characters. Numeric changes become
   `DimensionAnnotationChanged` with a note that the written value is not
   checked against the drawn geometry.

## Change fusion (M5)

Implementation: `crates/change-fusion`.

Raster records, vector records and text differences whose boxes come within
6 px of each other are merged into one record (union-find). Category and
primary method follow the most exact evidence: text, then vector, then raster;
conflicting geometry categories become `Modified`. `evidence_methods` lists
every analysis that saw the change; `text` keeps before/after strings.
Confidence is the best item's, +0.05 when two or more analyses agree, x0.7 with
a note when only the rendered image shows a change on a page where vector or
text analysis ran. Move links are carried over to the merged records.
