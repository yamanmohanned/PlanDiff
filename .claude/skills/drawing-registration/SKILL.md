---
name: drawing-registration
description: Use when changing or debugging alignment of drawing revisions (crates/registration-engine), its metrics, or registration ground truth.
---

# Drawing registration

## Purpose and activation
Any change to `crates/registration-engine`, registration metrics, or the
synthetic presentation transforms.

## Procedure
1. Use the least flexible model: identity, translation, similarity. No shear,
   perspective or non-rigid warp for exported drawings.
2. Coarse: Fourier-Mellin (log-polar of high-pass log spectrum) + right-angle
   and sheet-size priors; score candidates with *symmetric* chamfer agreement
   to avoid degenerate scales.
3. Refine with **point-to-line** ICP on edge pixels with normals, a pyramid,
   shrinking gates and Huber weights. Reject correspondences whose normals
   disagree by > 70 deg.
4. Report inlier ratio, median/p90 residual, coverage and a verdict. Unreliable
   must make results non-authoritative.

## Common failure modes (seen in this repo)
- **Trimmed point-to-point ICP locks onto a wrong offset** when many points lie
  on lines parallel to the error (they have zero residual and survive trimming).
  Fixed by point-to-line residuals (2026-12-28, quarter-turn benchmark went from
  67% to 100% reliable).
- **Matching opposite sides of a stroke** (thick walls): use edge polarity.
- **Polarity classes on OR-pooled pyramids** depend on scan order and bias
  rotated pairs: recompute edges on a downsampled grey image instead.
- **Pixel-centre convention**: rasterisers sample at i + 0.5. Ground truth must
  be converted to index space (`S(-0.5) . T . S(0.5)`), otherwise quarter turns
  appear 1 px wrong and scaled pairs ~0.2 px wrong.

## Validation
- `cargo test --release -p plandiff-registration`
- Eval columns "Median/Max reg. err" <= 1.5 px and "Reliable" 100% on all
  non-unrelated scenarios; "unrelated" must be 0% reliable.

## References
Reddy & Chatterji (1996) FFT-based registration; Chen & Medioni (1992)
point-to-plane ICP; Umeyama (1991) similarity estimation; Felzenszwalb &
Huttenlocher (2012) distance transforms.
