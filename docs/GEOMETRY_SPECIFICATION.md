# Geometry specification

- **Coordinates.** Raster space: x right, y down, integer pixel indices are
  sample positions. PDF space (points, y up) is converted by the renderer using
  the page's initial transform (rotation and crop box respected).
- **Transforms.** `SimilarityTransform {a, b, tx, ty}`; `then` composes left to
  right (`p -> other(self(p))`); `inverse` is exact. Forward (original ->
  revised) and inverse transforms are stored in every registration report and
  every change carries bounds in both frames.
- **Rectangles.** `Rect` is axis-aligned with `x0 <= x1`, `y0 <= y1`; bounds of a
  transformed rectangle are the bounding box of its four mapped corners.
- **Distances.** Exact Euclidean distance transform with nearest-feature indices
  (property-tested against brute force).
- **Tolerances.** Comparison tolerance 1.5 px, significance 2.6 px, registration
  inlier 1.5 px at the comparison resolution. Scale them with DPI when changing
  `render_dpi` (pending: automatic scaling).
- **Vector geometry (M5).** PDF paths are normalised to straight centreline
  segments in the comparison pixel frame (curves flattened at 0.1 px). Geometry
  is compared as centreline point sets (0.5 px sampling, point-to-segment
  distance via an 8 px uniform grid), which makes it invariant to entity order,
  direction, splitting and primitive type. DXF and block/instance handling are
  pending; layers are not yet compared.
