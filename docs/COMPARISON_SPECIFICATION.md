# Comparison specification (raster baseline)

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
