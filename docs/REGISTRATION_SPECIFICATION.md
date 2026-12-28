# Registration specification

Implementation: `crates/registration-engine`.

## Model

Similarity transform `x' = a x - b y + tx, y' = b x + a y + ty` mapping original
pixel indices to revised pixel indices. No reflection, no shear, no
perspective, no non-rigid warping: drawing presentation changes are
translation, rotation (incl. quarter turns) and uniform scale (DPI). The
least flexible model that explains the data is selected: identity, then
translation, then similarity.

## Pipeline

1. Ink mask and edge pixels (ink minus its 3x3 erosion). For each edge pixel a
   Sobel normal angle (dark to light) is stored.
2. Identity fast path: if >= 97% of original edge samples lie within 1.5 px of
   revised edges with median <= 0.35 px and equal sizes, return Identity.
3. Coarse search on a 512x512 canvas (each sheet box-downsampled to fit 68% of
   the canvas): Fourier-Mellin (high-pass log spectrum, log-polar, phase
   correlation) gives rotation/scale candidates (both senses, +180 deg);
   right-angle rotations at unit and sheet-area scale are added as priors. Each
   candidate gets a phase-correlation translation and a 12-iteration ICP
   polish, and is ranked by symmetric chamfer agreement (min of A->B and B->A
   inlier fractions).
4. Refinement: point-to-line ICP on a 4x, 2x, 1x pyramid (gates 6 -> 1.5 px,
   6 -> 1.5 px, 4 -> 1.0 px). Residuals are measured along the target edge
   normal so long lines can slide; correspondences whose normals disagree by
   more than 70 deg (opposite sides of a stroke) are rejected; residuals beyond
   1 px are Huber-weighted. Real design changes therefore have little pull.
5. Least-flexible selection: if rotation and scale displace the farthest
   corner by < 0.25 px, a translation-only fit is used when it is as good.
6. Metrics on original edge samples: inlier ratio (within 1.5 px), median and
   p90 residual of correspondences within 6 px, overlap coverage of the revised
   sheet.

## Quality verdict

| Verdict | Rule |
|---|---|
| Reliable | inliers >= 55%, median <= 1.0 px, coverage >= 20% |
| Questionable | inliers >= 35%, median <= 2.0 px, coverage >= 10% |
| Unreliable | otherwise, or < 200 edge samples, or scale outside [0.2, 5] |

Unreliable results are non-authoritative. A warning is added when coverage is
below 90%.

## Manual alignment

`transform_from_control_points` fits translation (1 pair) or similarity
(2+ pairs, least squares). Available in the CLI (`--control-points`); the UI
for picking points is pending (M7).

## Measured accuracy

See `BENCHMARKS.md`. Truth transforms are converted to the pixel-index
convention (`T_index = S(-0.5) . T . S(0.5)`), which matters for scale and
quarter turns.
