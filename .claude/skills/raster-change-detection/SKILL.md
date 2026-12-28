---
name: raster-change-detection
description: Use when changing raster comparison thresholds, grouping, classification or evidence layers (crates/raster-diff), or when a benchmark shows false positives/negatives.
---

# Raster change detection

## Purpose and activation
Edits to `crates/raster-diff`, `ComparisonSettings`, or investigation of
precision/recall regressions.

## Procedure
1. Compare **ink to ink distance**, not pixel subtraction. Tolerance (1.5 px at
   150 DPI) absorbs anti-aliasing, resampling and line-weight growth.
2. Require **significance** (max separation >= 2.6 px) per region; count
   suppressed sliver regions so suppression stays visible.
3. Remove specks by connected-component size, never by morphological opening
   (it deletes 1 px lines).
4. Restrict to common coverage; report outside-coverage ink as statistics.
5. Keep raw candidate masks as evidence next to filtered masks.

## Failure modes
- Tolerance 2.5 px swallowed single-digit edits in 2 mm text (8 -> 4 missed);
  1.5 px plus significance 2.6 px recovered that edit while still rejecting
  the slivers produced by rotation and DPI changes.
- Remaining limit: glyph edits whose strokes stay within ~2.6 px (8 -> 6 at
  13 px cap height) are missed at 150 DPI. Do not lower significance without
  re-running the rotation and DPI scenarios.
- Grouping distance too large merges independent changes; too small splits one
  wall move into several records.

## Validation
`cargo test --release -p plandiff-core` (mandatory scenarios) and
`plandiff eval --split dev --pairs 8`: zero FP on presentation-only scenarios,
recall >= 95% on change scenarios. Report holdout numbers only after tuning.
