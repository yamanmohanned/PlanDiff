//! Vector comparison (see `docs/GEOMETRY_SPECIFICATION.md`).
//!
//! Geometry is compared as point sets on segment centrelines, not as
//! serialized objects: a sample on one revision's geometry is unchanged when a
//! segment of the other revision passes within `tolerance_px`. This makes the
//! comparison insensitive to entity order, reversed directions, split or merged
//! segments, rectangles drawn as four lines, and curve flattening, while any
//! geometric displacement beyond the tolerance is reported. Stroke width is
//! compared separately and reported as a presentation property.

use plandiff_contracts::{Point, SimilarityTransform};
use plandiff_image::Mask;
use plandiff_import::Segment;
use rayon::prelude::*;

const CELL: f64 = 8.0;
const STEP: f64 = 0.5;

/// Uniform grid of segment indices over a `w x h` frame.
struct Grid {
    cols: usize,
    rows: usize,
    cells: Vec<Vec<u32>>,
}

impl Grid {
    fn new(segs: &[Segment], w: usize, h: usize, pad: f64) -> Self {
        let cols = (w as f64 / CELL).ceil() as usize + 1;
        let rows = (h as f64 / CELL).ceil() as usize + 1;
        let mut cells = vec![Vec::new(); cols * rows];
        for (k, s) in segs.iter().enumerate() {
            let x0 = (s.a.x.min(s.b.x) - pad).max(0.0);
            let x1 = (s.a.x.max(s.b.x) + pad).min(w as f64);
            let y0 = (s.a.y.min(s.b.y) - pad).max(0.0);
            let y1 = (s.a.y.max(s.b.y) + pad).min(h as f64);
            if x1 < x0 || y1 < y0 {
                continue;
            }
            for cy in (y0 / CELL) as usize..=((y1 / CELL) as usize).min(rows - 1) {
                for cx in (x0 / CELL) as usize..=((x1 / CELL) as usize).min(cols - 1) {
                    cells[cy * cols + cx].push(k as u32);
                }
            }
        }
        Self { cols, rows, cells }
    }

    /// Whether a segment within `tol` of `p` has a stroke width compatible
    /// with `width` (same fill kind, within 0.25 px or 20%).
    fn any_same_width(&self, segs: &[Segment], p: Point, tol: f64, width: f32, filled: bool) -> bool {
        let (cx, cy) = ((p.x / CELL) as usize, (p.y / CELL) as usize);
        if p.x < 0.0 || p.y < 0.0 || cx >= self.cols || cy >= self.rows {
            return false;
        }
        self.cells[cy * self.cols + cx].iter().any(|&k| {
            let o = &segs[k as usize];
            let width_ok = o.filled != filled || filled || ((o.width - width).abs() as f64) <= (0.25f64).max(0.2 * o.width.max(width) as f64);
            width_ok && point_segment_distance(p, o) <= tol
        })
    }

    /// Nearest segment (index, distance) within the cell of `p`.
    fn nearest(&self, segs: &[Segment], p: Point) -> Option<(u32, f64)> {
        if p.x < 0.0 || p.y < 0.0 {
            return None;
        }
        let (cx, cy) = ((p.x / CELL) as usize, (p.y / CELL) as usize);
        if cx >= self.cols || cy >= self.rows {
            return None;
        }
        let mut best: Option<(u32, f64)> = None;
        for &k in &self.cells[cy * self.cols + cx] {
            let d = point_segment_distance(p, &segs[k as usize]);
            if best.is_none_or(|b| d < b.1) {
                best = Some((k, d));
            }
        }
        best
    }
}

pub fn point_segment_distance(p: Point, s: &Segment) -> f64 {
    let (dx, dy) = (s.b.x - s.a.x, s.b.y - s.a.y);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p.x - s.a.x) * dx + (p.y - s.a.y) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (s.a.x + t * dx, s.a.y + t * dy);
    ((p.x - qx).powi(2) + (p.y - qy).powi(2)).sqrt()
}

#[derive(Debug, Clone, Default)]
pub struct VectorStats {
    pub original_segments: usize,
    pub revised_segments: usize,
    pub samples_compared: u64,
    pub uncovered_original: u64,
    pub uncovered_revised: u64,
    pub width_changed_samples: u64,
}

pub struct VectorDiff {
    /// Revised-frame pixels with geometry only in the revised revision.
    pub added: Mask,
    /// Revised-frame pixels with (aligned) original geometry absent in the revised revision.
    pub removed: Mask,
    /// Separation (px) of each changed pixel from the other revision's geometry
    /// (capped at 4 x cell size when nothing is near).
    pub sep_added: Vec<f32>,
    pub sep_removed: Vec<f32>,
    /// Pixels where geometry matches but stroke width differs (presentation).
    pub width_changed: Mask,
    pub stats: VectorStats,
}

fn map_segments(segs: &[Segment], t: &SimilarityTransform) -> Vec<Segment> {
    let s = t.scale() as f32;
    segs.iter().map(|g| Segment { a: t.apply(g.a), b: t.apply(g.b), width: g.width * s, filled: g.filled }).collect()
}

struct Sample {
    idx: usize,
    sep: f32,
    width_changed: bool,
}

/// Samples of `from` not covered by `to` (and width mismatches) inside `coverage`.
fn uncovered(from: &[Segment], to: &[Segment], grid: &Grid, coverage: &Mask, tol: f64) -> (Vec<Sample>, u64) {
    let (w, h) = (coverage.w, coverage.h);
    let far = (4.0 * CELL) as f32;
    let results: Vec<(Vec<Sample>, u64)> = from
        .par_iter()
        .map(|s| {
            let mut out = Vec::new();
            let len = s.a.distance(&s.b);
            let n = (len / STEP).ceil().max(1.0) as usize;
            let mut count = 0u64;
            for i in 0..=n {
                let t = i as f64 / n as f64;
                let p = Point::new(s.a.x + (s.b.x - s.a.x) * t, s.a.y + (s.b.y - s.a.y) * t);
                let (xi, yi) = (p.x.round(), p.y.round());
                if xi < 0.0 || yi < 0.0 || xi >= w as f64 || yi >= h as f64 {
                    continue;
                }
                let idx = yi as usize * w + xi as usize;
                if coverage.data[idx] == 0 {
                    continue;
                }
                count += 1;
                match grid.nearest(to, p) {
                    Some((_, d)) if d <= tol => {
                        // Several segments can coincide (a window line inside a wall);
                        // a width change needs every coincident segment to differ.
                        if !s.filled && !grid.any_same_width(to, p, tol, s.width, s.filled) {
                            out.push(Sample { idx, sep: 0.0, width_changed: true });
                        }
                    }
                    Some((_, d)) => out.push(Sample { idx, sep: d as f32, width_changed: false }),
                    None => out.push(Sample { idx, sep: far, width_changed: false }),
                }
            }
            (out, count)
        })
        .collect();
    let total = results.iter().map(|r| r.1).sum();
    (results.into_iter().flat_map(|r| r.0).collect(), total)
}

/// Compare original geometry (original frame) with revised geometry (revised
/// frame) through `t`, restricted to `coverage` (revised frame).
pub fn compare(original: &[Segment], revised: &[Segment], t: &SimilarityTransform, coverage: &Mask, tolerance_px: f64) -> VectorDiff {
    let (w, h) = (coverage.w, coverage.h);
    let a = map_segments(original, t);
    let pad = tolerance_px.max(1.0) + CELL;
    let grid_a = Grid::new(&a, w, h, pad);
    let grid_b = Grid::new(revised, w, h, pad);
    let (miss_a, na) = uncovered(&a, revised, &grid_b, coverage, tolerance_px);
    let (miss_b, nb) = uncovered(revised, &a, &grid_a, coverage, tolerance_px);
    let mut added = Mask::new(w, h);
    let mut removed = Mask::new(w, h);
    let mut width_changed = Mask::new(w, h);
    let mut sep_added = vec![0f32; w * h];
    let mut sep_removed = vec![0f32; w * h];
    let mut stats = VectorStats { original_segments: original.len(), revised_segments: revised.len(), samples_compared: na + nb, ..Default::default() };
    for s in &miss_a {
        if s.width_changed {
            width_changed.data[s.idx] = 1;
            stats.width_changed_samples += 1;
        } else {
            removed.data[s.idx] = 1;
            sep_removed[s.idx] = sep_removed[s.idx].max(s.sep);
            stats.uncovered_original += 1;
        }
    }
    for s in &miss_b {
        if s.width_changed {
            width_changed.data[s.idx] = 1;
            stats.width_changed_samples += 1;
        } else {
            added.data[s.idx] = 1;
            sep_added[s.idx] = sep_added[s.idx].max(s.sep);
            stats.uncovered_revised += 1;
        }
    }
    // Junctions of changed geometry (an old wall end lying on a heavier wall)
    // look like width changes; keep only width changes away from real changes.
    let near_change = added.or(&removed).dilate_disk(12.0);
    let width_changed = width_changed.and_not(&near_change);
    stats.width_changed_samples = width_changed.count();
    VectorDiff { added, removed, sep_added, sep_removed, width_changed, stats }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(x0: f64, y0: f64, x1: f64, y1: f64) -> Segment {
        Segment { a: Point::new(x0, y0), b: Point::new(x1, y1), width: 2.0, filled: false }
    }

    fn full(w: usize, h: usize) -> Mask {
        Mask::filled(w, h)
    }

    #[test]
    fn equivalent_serialisations_produce_nothing() {
        // A rectangle as four lines vs. reversed, split and reordered pieces.
        let a = vec![seg(10.0, 10.0, 90.0, 10.0), seg(90.0, 10.0, 90.0, 60.0), seg(90.0, 60.0, 10.0, 60.0), seg(10.0, 60.0, 10.0, 10.0)];
        let b = vec![
            seg(10.0, 10.0, 10.0, 60.0),
            seg(50.0, 10.0, 10.0, 10.0),
            seg(90.0, 10.0, 50.0, 10.0),
            seg(10.0, 60.0, 37.3, 60.0),
            seg(37.3, 60.0, 90.0, 60.0),
            seg(90.0, 60.0, 90.0, 10.0),
        ];
        let d = compare(&a, &b, &SimilarityTransform::IDENTITY, &full(100, 80), 0.6);
        assert_eq!(d.added.count() + d.removed.count() + d.width_changed.count(), 0);
    }

    #[test]
    fn small_moves_beyond_tolerance_are_found() {
        let a = vec![seg(10.0, 20.0, 80.0, 20.0)];
        let b = vec![seg(10.0, 21.5, 80.0, 21.5)];
        let d = compare(&a, &b, &SimilarityTransform::IDENTITY, &full(100, 40), 0.6);
        assert!(d.added.count() > 50 && d.removed.count() > 50);
        let i = 21 * 100 + 40;
        assert!((d.sep_added[i] - 1.5).abs() < 0.01 || (d.sep_added[22 * 100 + 40] - 1.5).abs() < 0.01);
    }

    #[test]
    fn transform_is_applied_to_original() {
        let a = vec![seg(10.0, 10.0, 50.0, 10.0)];
        let t = SimilarityTransform::from_params(2.0, 0.0, 5.0, 3.0);
        let b = vec![seg(25.0, 23.0, 105.0, 23.0)];
        let d = compare(&a, &b, &t, &full(120, 40), 0.6);
        assert_eq!(d.added.count() + d.removed.count(), 0);
    }

    #[test]
    fn width_change_is_presentation_only() {
        let a = vec![seg(10.0, 10.0, 60.0, 10.0)];
        let mut b = a.clone();
        b[0].width = 4.0;
        let d = compare(&a, &b, &SimilarityTransform::IDENTITY, &full(80, 20), 0.6);
        assert_eq!(d.added.count() + d.removed.count(), 0);
        assert!(d.width_changed.count() > 40);
    }

    #[test]
    fn outside_coverage_is_ignored() {
        let a = vec![seg(10.0, 10.0, 60.0, 10.0)];
        let b: Vec<Segment> = vec![];
        let mut cov = Mask::new(80, 20);
        for x in 0..30 {
            for y in 0..20 {
                cov.set(x, y, true);
            }
        }
        let d = compare(&a, &b, &SimilarityTransform::IDENTITY, &cov, 0.6);
        assert!(d.removed.count() > 0 && d.removed.count() <= 21);
    }
}
