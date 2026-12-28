---
name: vector-text-comparison
description: Use when changing native PDF extraction (crates/document-import/src/pdf_content.rs), vector-diff, text-diff or change-fusion, or when vector PDFs show false or missing changes.
---

# Vector and text comparison

## Purpose and activation
Any change to native geometry/text extraction, the vector or text comparators,
or fusion rules.

## Procedure
1. Compare geometry as centreline point sets (sample 0.5 px, point-to-segment
   distance), never as serialized objects. Order, direction, splitting and
   primitive type must not matter.
2. Stroke width is a presentation property. A width change needs *every*
   coincident segment to differ (a window line sits inside a wall line), and
   width differences near real changes are junction artefacts.
3. Text: compare verbatim strings after collapsing whitespace only. Never
   normalise decimals, signs, separators, units or symbols. Numeric changes get
   a note that the value is not checked against geometry.
4. Fusion: text > vector > raster for category and primary method; keep every
   source in `evidence_methods`; raster-only findings on vector pages get a
   note and lower confidence, not deletion.

## Failure modes seen here
- Equivalence fixture first produced 45 false changes: reversing primitives
  inside an element moved paper-coloured fills before the walls they cut, so
  the *rendering* differed. Equivalent rewrites must keep painting order.
- 10,355 "width changed" samples on an identical drawing: nearest-segment width
  comparison picked a thin window line inside a thick wall.
- If only one revision has native text, text diff would report everything as
  added/removed; skip it with a note instead.

## Validation
`cargo test --release -p plandiff-vector-diff -p plandiff-text-diff -p plandiff-fusion -p plandiff-core`;
`plandiff eval --split dev --only "PDF"`: 0 FP on "same geometry, rewritten PDF",
100% recall and full "Exact text" on the vector scenarios.
