//! Registration engine: aligns the original revision onto the revised one.
//!
//! Pipeline (see `docs/REGISTRATION_SPECIFICATION.md`):
//! 1. Ink and ink-boundary extraction on both rasters.
//! 2. Identity fast path (same presentation).
//! 3. Coarse candidates on a 512x512 canvas: Fourier-Mellin rotation/scale,
//!    sheet-size-ratio scales and right-angle rotations; translation by phase
//!    correlation; ranked by symmetric chamfer agreement.
//! 4. Multi-resolution trimmed ICP on ink boundaries (similarity model).
//! 5. Least-flexible model selection (identity < translation < similarity).
//! 6. Quality metrics and an explicit reliability verdict.

mod fft;
mod icp;

pub use icp::{fit_similarity, fit_translation};

use fft::{log_polar_shift_to_params, log_polar_spectrum, Fft2};
use icp::{refine, Model};
use plandiff_contracts::{
    Point, RegistrationQuality, RegistrationReport, SimilarityTransform, TransformKind,
};
use plandiff_image::{distance_transform, DistanceField, Gray, Mask};

#[derive(Debug, Clone)]
pub struct RegistrationOptions {
    pub ink_contrast: u8,
    /// Correspondence distance (px) counted as an inlier.
    pub inlier_distance_px: f64,
    pub max_points: usize,
    pub canvas: usize,
}

impl Default for RegistrationOptions {
    fn default() -> Self {
        Self { ink_contrast: 60, inlier_distance_px: 1.5, max_points: 60_000, canvas: 512 }
    }
}

/// Inputs prepared once and shared by registration and diffing.
pub struct Prepared {
    pub ink: Mask,
    pub edges: Mask,
    /// Edge polarity per pixel: 0 = not an edge, 1..=4 = outward normal
    /// pointing +x, +y, -x, -y. Used to reject matches between opposite
    /// sides of the same stroke.
    pub edge_class: Vec<u8>,
    pub edge_field: DistanceField,
}

pub fn prepare(gray: &Gray, ink_contrast: u8) -> Prepared {
    let ink = plandiff_image::ink_mask(gray, ink_contrast);
    let edges = ink.and_not(&ink.erode(1));
    let edge_class = edge_classes(&ink, &edges);
    let edge_field = distance_transform(&edges);
    Prepared { ink, edges, edge_class, edge_field }
}

fn edge_classes(ink: &Mask, edges: &Mask) -> Vec<u8> {
    let (w, h) = (ink.w, ink.h);
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if edges.data[i] == 0 {
                continue;
            }
            let bg = |xx: isize, yy: isize| {
                xx < 0 || yy < 0 || xx >= w as isize || yy >= h as isize || ink.data[yy as usize * w + xx as usize] == 0
            };
            let (xi, yi) = (x as isize, y as isize);
            // Outward normal from the background side, weighted by sides.
            let gx = bg(xi + 1, yi) as i32 - bg(xi - 1, yi) as i32;
            let gy = bg(xi, yi + 1) as i32 - bg(xi, yi - 1) as i32;
            out[i] = if gx == 0 && gy == 0 {
                0
            } else if gx.abs() >= gy.abs() {
                if gx > 0 { 1 } else { 3 }
            } else if gy > 0 {
                2
            } else {
                4
            };
        }
    }
    out
}

fn downsample_classes(classes: &[u8], w: usize, h: usize, f: usize) -> Vec<u8> {
    if f <= 1 {
        return classes.to_vec();
    }
    let ow = w.div_ceil(f);
    let oh = h.div_ceil(f);
    let mut out = vec![0u8; ow * oh];
    for y in 0..h {
        for x in 0..w {
            let c = classes[y * w + x];
            if c != 0 {
                out[(y / f) * ow + x / f] = c;
            }
        }
    }
    out
}

/// Sample edge points together with their polarity class.
fn sample_classed(mask: &Mask, classes: &[u8], max_points: usize) -> (Vec<Point>, Vec<u8>) {
    let pts = sample_points(mask, max_points);
    let cls = pts.iter().map(|p| classes[p.y as usize * mask.w + p.x as usize]).collect();
    (pts, cls)
}

/// Deterministic, spatially even subsample of set pixels.
fn sample_points(mask: &Mask, max_points: usize) -> Vec<Point> {
    let total = mask.count() as usize;
    if total == 0 {
        return Vec::new();
    }
    let stride = total.div_ceil(max_points).max(1);
    let mut out = Vec::with_capacity(total / stride + 1);
    let mut k = 0usize;
    for (i, &v) in mask.data.iter().enumerate() {
        if v != 0 {
            if k % stride == 0 {
                out.push(Point::new((i % mask.w) as f64, (i / mask.w) as f64));
            }
            k += 1;
        }
    }
    out
}

fn scale_frame(t: &SimilarityTransform, f: f64) -> SimilarityTransform {
    // T expressed in a frame where coordinates are divided by f.
    SimilarityTransform { a: t.a, b: t.b, tx: t.tx / f, ty: t.ty / f }
}

/// Residual statistics of `points` mapped through `t` against `field`.
#[derive(Debug, Clone, Copy)]
pub struct AlignmentStats {
    pub inlier_ratio: f64,
    pub median: f64,
    pub p90: f64,
    pub considered: usize,
}

pub fn alignment_stats(points: &[Point], field: &DistanceField, t: &SimilarityTransform, inlier: f64) -> AlignmentStats {
    let mut ds: Vec<f64> = Vec::with_capacity(points.len());
    let mut considered = 0usize;
    let mut inliers = 0usize;
    for &p in points {
        let q = t.apply(p);
        if let Some(d) = field.dist_at(q.x, q.y) {
            considered += 1;
            let d = d as f64;
            if d <= inlier {
                inliers += 1;
            }
            // Residual statistics use gated correspondences only, so real
            // changes do not masquerade as misregistration.
            if d <= 4.0 * inlier {
                ds.push(d);
            }
        }
    }
    ds.sort_by(f64::total_cmp);
    let pct = |q: f64| if ds.is_empty() { f64::INFINITY } else { ds[((ds.len() - 1) as f64 * q).round() as usize] };
    AlignmentStats {
        inlier_ratio: if considered == 0 { 0.0 } else { inliers as f64 / considered as f64 },
        median: pct(0.5),
        p90: pct(0.9),
        considered,
    }
}

fn coverage(t: &SimilarityTransform, aw: usize, ah: usize, bw: usize, bh: usize) -> f64 {
    let inv = t.inverse();
    let n = 64;
    let mut inside = 0;
    for j in 0..n {
        for i in 0..n {
            let p = Point::new((i as f64 + 0.5) * bw as f64 / n as f64, (j as f64 + 0.5) * bh as f64 / n as f64);
            let q = inv.apply(p);
            if q.x >= 0.0 && q.y >= 0.0 && q.x <= aw as f64 && q.y <= ah as f64 {
                inside += 1;
            }
        }
    }
    inside as f64 / (n * n) as f64
}

struct Canvas {
    factor: f64,
    offset: Point,
    density: Vec<f32>,
    ink: Mask,
}

fn make_canvas(gray: &Gray, ink: &Mask, n: usize) -> Canvas {
    let max_dim = gray.w.max(gray.h) as f64;
    let factor = (max_dim / (0.68 * n as f64)).ceil().max(1.0) as usize;
    let small = gray.downsample(factor);
    let small_ink = ink.downsample_or(factor);
    let ox = ((n - small.w) / 2) as f64;
    let oy = ((n - small.h) / 2) as f64;
    let mut density = vec![0f32; n * n];
    let mut cink = Mask::new(n, n);
    for y in 0..small.h {
        for x in 0..small.w {
            let i = (y + oy as usize) * n + x + ox as usize;
            density[i] = (255 - small.data[y * small.w + x]) as f32 / 255.0;
            cink.data[i] = small_ink.data[y * small.w + x];
        }
    }
    Canvas { factor: factor as f64, offset: Point::new(ox, oy), density, ink: cink }
}

fn warp_density(src: &[f32], n: usize, t: &SimilarityTransform) -> Vec<f32> {
    let inv = t.inverse();
    let mut out = vec![0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let p = inv.apply(Point::new(x as f64, y as f64));
            let (xi, yi) = (p.x.round(), p.y.round());
            if xi >= 0.0 && yi >= 0.0 && xi < n as f64 && yi < n as f64 {
                out[y * n + x] = src[yi as usize * n + xi as usize];
            }
        }
    }
    out
}

/// Symmetric chamfer agreement in [0, 1] between canvas inks under `t` (A->B).
fn symmetric_score(pa: &[Point], pb: &[Point], fa: &DistanceField, fb: &DistanceField, t: &SimilarityTransform) -> f64 {
    let ab = alignment_stats(pa, fb, t, 1.5).inlier_ratio;
    let ba = alignment_stats(pb, fa, &t.inverse(), 1.5).inlier_ratio;
    ab.min(ba)
}

/// Coarse search; returns the best original->revised transform in full-resolution pixels.
fn coarse(a: &Gray, ink_a: &Mask, b: &Gray, ink_b: &Mask, n: usize) -> (SimilarityTransform, f64) {
    let ca = make_canvas(a, ink_a, n);
    let cb = make_canvas(b, ink_b, n);
    let fft = Fft2::new(n);
    let fa = fft.forward(&ca.density);
    let fb = fft.forward(&cb.density);
    let center = Point::new(n as f64 / 2.0, n as f64 / 2.0);

    let mut candidates: Vec<(f64, f64)> = Vec::new();
    // Fourier-Mellin rotation/scale estimate (both rotation senses, +180 deg ambiguity).
    let lpa = log_polar_spectrum(&fft, &fa);
    let lpb = log_polar_spectrum(&fft, &fb);
    let (shift, _) = fft.phase_correlate(&fft.forward(&lpa), &fft.forward(&lpb));
    let (rot, scale) = log_polar_shift_to_params(n, shift);
    for r in [rot, -rot] {
        for s in [scale, 1.0 / scale] {
            candidates.push((r, s));
            candidates.push((r + std::f64::consts::PI, s));
        }
    }
    // Presentation priors: right-angle rotations at the canvas scale ratio and at unit physical scale.
    let size_ratio = ((b.w * b.h) as f64 / (a.w * a.h) as f64).sqrt() * ca.factor / cb.factor;
    let unit = ca.factor / cb.factor;
    for k in 0..4 {
        let r = k as f64 * std::f64::consts::FRAC_PI_2;
        candidates.push((r, unit));
        candidates.push((r, size_ratio));
    }

    let pa: Vec<Point> = sample_points(&ca.ink, 6000);
    let pb: Vec<Point> = sample_points(&cb.ink, 6000);
    let dfa = distance_transform(&ca.ink);
    let dfb = distance_transform(&cb.ink);

    let mut best = (SimilarityTransform::IDENTITY, -1.0);
    for (r, s) in candidates {
        if !(0.1..=10.0).contains(&s) || !s.is_finite() {
            continue;
        }
        let rs = SimilarityTransform::about(center, s, r);
        let warped = warp_density(&ca.density, n, &rs);
        let (t, _) = fft.phase_correlate(&fft.forward(&warped), &fb);
        let tc = rs.then(&SimilarityTransform::translation(t.0, t.1));
        // A short coarse ICP polish makes candidate scores comparable.
        let tc = refine(&pa, None, &icp::Target { field: &dfb, classes: None }, tc, Model::Similarity, 4.0, 1.5, 0.8, 12);
        let score = symmetric_score(&pa, &pb, &dfa, &dfb, &tc);
        if score > best.1 {
            best = (tc, score);
        }
    }
    // Lift canvas transform to full resolution.
    let to_canvas_a = SimilarityTransform::scaling(1.0 / ca.factor).then(&SimilarityTransform::translation(ca.offset.x, ca.offset.y));
    let from_canvas_b = SimilarityTransform::translation(-cb.offset.x, -cb.offset.y).then(&SimilarityTransform::scaling(cb.factor));
    (to_canvas_a.then(&best.0).then(&from_canvas_b), best.1)
}

/// Estimate the transform mapping `original` pixels onto `revised` pixels.
pub fn register(original: &Gray, revised: &Gray, opts: &RegistrationOptions) -> RegistrationReport {
    let pa = prepare(original, opts.ink_contrast);
    let pb = prepare(revised, opts.ink_contrast);
    register_prepared(original, &pa, revised, &pb, opts, None)
}

pub fn register_prepared(
    original: &Gray,
    pa: &Prepared,
    revised: &Gray,
    pb: &Prepared,
    opts: &RegistrationOptions,
    manual: Option<SimilarityTransform>,
) -> RegistrationReport {
    let (pts_a, cls_a) = sample_classed(&pa.edges, &pa.edge_class, opts.max_points);
    let full_b = icp::Target { field: &pb.edge_field, classes: Some(&pb.edge_class) };
    let mut warnings = Vec::new();
    let finish = |t: SimilarityTransform, kind: TransformKind, method: &str, mut warnings: Vec<String>| {
        let st = alignment_stats(&pts_a, &pb.edge_field, &t, opts.inlier_distance_px);
        let cov = coverage(&t, original.w, original.h, revised.w, revised.h);
        let mut quality = if st.inlier_ratio >= 0.55 && st.median <= 1.0 && cov >= 0.2 {
            RegistrationQuality::Reliable
        } else if st.inlier_ratio >= 0.35 && st.median <= 2.0 && cov >= 0.1 {
            RegistrationQuality::Questionable
        } else {
            RegistrationQuality::Unreliable
        };
        if pts_a.len() < 200 || pb.edges.count() < 200 {
            quality = RegistrationQuality::Unreliable;
            warnings.push("Too little drawing content to establish a reliable alignment.".into());
        }
        let s = t.scale();
        if !(0.2..=5.0).contains(&s) {
            quality = RegistrationQuality::Unreliable;
            warnings.push(format!("Implausible scale factor {s:.3} between revisions."));
        }
        match quality {
            RegistrationQuality::Unreliable => warnings.push(
                "Alignment is unreliable: detected changes must not be treated as authoritative. Use manual alignment or check that the correct sheets are paired.".into(),
            ),
            RegistrationQuality::Questionable => warnings.push(
                "Alignment quality is questionable: verify detected changes against the source drawings.".into(),
            ),
            RegistrationQuality::Reliable => {}
        }
        if cov < 0.9 {
            warnings.push(format!(
                "Revisions overlap on {:.0}% of the revised sheet; content outside the common area is not compared.",
                cov * 100.0
            ));
        }
        RegistrationReport {
            transform: t,
            inverse_transform: t.inverse(),
            kind,
            method: method.to_string(),
            scale: s,
            rotation_deg: t.rotation_deg(),
            inlier_ratio: st.inlier_ratio,
            median_residual_px: st.median,
            p90_residual_px: st.p90,
            overlap_coverage: cov,
            quality,
            warnings,
        }
    };

    if let Some(m) = manual {
        return finish(m, TransformKind::Manual, "manual control points", warnings);
    }

    // Identity fast path.
    let id_stats = alignment_stats(&pts_a, &pb.edge_field, &SimilarityTransform::IDENTITY, opts.inlier_distance_px);
    if id_stats.inlier_ratio >= 0.97 && id_stats.median <= 0.35 && original.w == revised.w && original.h == revised.h {
        return finish(SimilarityTransform::IDENTITY, TransformKind::Identity, "identity check", warnings);
    }

    let (t0, coarse_score) = coarse(original, &pa.ink, revised, &pb.ink, opts.canvas);
    if coarse_score < 0.2 {
        warnings.push(format!("Coarse alignment found weak agreement ({:.0}%).", coarse_score * 100.0));
    }

    // Multi-resolution trimmed ICP on ink boundaries.
    let mut t = t0;
    for &f in &[4usize, 2] {
        let ea = pa.edges.downsample_or(f);
        let eb = pb.edges.downsample_or(f);
        let field = distance_transform(&eb);
        let ca = downsample_classes(&pa.edge_class, pa.edges.w, pa.edges.h, f);
        let cb = downsample_classes(&pb.edge_class, pb.edges.w, pb.edges.h, f);
        let (pts, cls) = sample_classed(&ea, &ca, opts.max_points / 2);
        let target = icp::Target { field: &field, classes: Some(&cb) };
        let tl = scale_frame(&t, f as f64);
        let tl = refine(&pts, Some(&cls), &target, tl, Model::Similarity, 5.0, 1.5, 0.8, 25);
        t = scale_frame(&tl, 1.0 / f as f64);
    }
    t = refine(&pts_a, Some(&cls_a), &full_b, t, Model::Similarity, 4.0, 1.0, 0.8, 30);
    let sim = alignment_stats(&pts_a, &pb.edge_field, &t, opts.inlier_distance_px);

    // Least-flexible model: prefer translation when rotation/scale are negligible
    // over the sheet (< 0.25 px at the farthest corner).
    let diag = ((original.w * original.w + original.h * original.h) as f64).sqrt();
    let rs_effect = ((t.scale() - 1.0).abs() + t.rotation_rad().abs()) * diag;
    if rs_effect < 0.25 {
        let tt = refine(&pts_a, Some(&cls_a), &full_b, SimilarityTransform::translation(t.tx, t.ty), Model::Translation, 2.0, 1.0, 0.8, 15);
        let ts = alignment_stats(&pts_a, &pb.edge_field, &tt, opts.inlier_distance_px);
        if ts.median <= sim.median + 0.05 && ts.inlier_ratio >= sim.inlier_ratio - 0.01 {
            if tt.tx.abs() < 0.25 && tt.ty.abs() < 0.25 {
                return finish(SimilarityTransform::IDENTITY, TransformKind::Identity, "coarse search + ICP (identity selected)", warnings);
            }
            return finish(tt, TransformKind::Translation, "coarse search + trimmed ICP (translation)", warnings);
        }
    }
    finish(t, TransformKind::Similarity, "Fourier-Mellin + trimmed ICP (similarity)", warnings)
}

/// Least-squares transform from manual control points (original -> revised).
/// One pair gives a translation, two or more a similarity transform.
pub fn transform_from_control_points(pairs: &[(Point, Point)]) -> Option<SimilarityTransform> {
    match pairs.len() {
        0 => None,
        1 => fit_translation(pairs),
        _ => fit_similarity(pairs),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plandiff_image::warp_similarity;

    /// A small synthetic "plan": frame, walls and some asymmetric detail.
    fn plan(w: usize, h: usize) -> Gray {
        let mut g = Gray::new(w, h, 255);
        let mut line = |x0: usize, y0: usize, x1: usize, y1: usize, t: usize| {
            for y in y0.min(y1)..=y0.max(y1) + t {
                for x in x0.min(x1)..=x0.max(x1) + t {
                    if x < w && y < h {
                        g.data[y * w + x] = 0;
                    }
                }
            }
        };
        line(20, 20, w - 30, 20, 3);
        line(20, 20, 20, h - 30, 3);
        line(20, h - 30, w - 30, h - 30, 3);
        line(w - 30, 20, w - 30, h - 30, 3);
        line(150, 20, 150, 300, 2);
        line(20, 300, 400, 300, 2);
        line(260, 120, 520, 120, 1);
        line(400, 300, 400, h - 30, 2);
        for k in 0..12 {
            line(60 + k * 9, 380, 60 + k * 9, 380 + (k % 4) * 9, 1);
        }
        line(500, 400, 560, 470, 1);
        g
    }

    fn check(truth: SimilarityTransform, bw: usize, bh: usize) -> RegistrationReport {
        let a = plan(640, 520);
        let (b, _) = warp_similarity(&a, &truth, bw, bh);
        let r = register(&a, &b, &RegistrationOptions::default());
        let mut worst: f64 = 0.0;
        for p in [Point::new(30.0, 30.0), Point::new(600.0, 40.0), Point::new(320.0, 260.0), Point::new(50.0, 480.0)] {
            worst = worst.max(r.transform.apply(p).distance(&truth.apply(p)));
        }
        assert!(worst < 1.5, "worst corner error {worst:.2}px, report {r:?}");
        r
    }

    #[test]
    fn identity() {
        let a = plan(640, 520);
        let r = register(&a, &a, &RegistrationOptions::default());
        assert_eq!(r.kind, TransformKind::Identity);
        assert_eq!(r.quality, RegistrationQuality::Reliable);
    }

    #[test]
    fn translation() {
        let r = check(SimilarityTransform::translation(17.0, -9.0), 640, 520);
        assert_eq!(r.kind, TransformKind::Translation);
    }

    #[test]
    fn small_rotation_and_shift() {
        let c = Point::new(320.0, 260.0);
        let t = SimilarityTransform::about(c, 1.0, 1.5f64.to_radians()).then(&SimilarityTransform::translation(8.0, 5.0));
        let r = check(t, 640, 520);
        assert_eq!(r.kind, TransformKind::Similarity);
    }

    #[test]
    fn scale_change() {
        check(SimilarityTransform::from_params(1.5, 0.0, 10.0, 6.0), 980, 800);
    }

    #[test]
    fn quarter_turn() {
        // Rotate 90 degrees clockwise (in image coordinates) into a portrait frame.
        let t = SimilarityTransform::from_params(1.0, std::f64::consts::FRAC_PI_2, 520.0, 0.0);
        check(t, 520, 640);
    }

    #[test]
    fn control_points() {
        let truth = SimilarityTransform::from_params(0.9, 0.2, 3.0, 4.0);
        let pairs: Vec<_> = [Point::new(0.0, 0.0), Point::new(100.0, 0.0), Point::new(0.0, 80.0)]
            .iter()
            .map(|&p| (p, truth.apply(p)))
            .collect();
        let t = transform_from_control_points(&pairs).unwrap();
        assert!(t.apply(Point::new(50.0, 50.0)).distance(&truth.apply(Point::new(50.0, 50.0))) < 1e-9);
    }

    #[test]
    fn unrelated_content_is_flagged() {
        let a = plan(640, 520);
        let mut b = Gray::new(640, 520, 255);
        for i in 0..b.data.len() {
            let (x, y) = (i % 640, i / 640);
            if (x * 7 + y * 13) % 97 < 3 || (x / 37 + y / 41) % 5 == 0 && (x % 37 == 0) {
                b.data[i] = 0;
            }
        }
        let r = register(&a, &b, &RegistrationOptions::default());
        assert_ne!(r.quality, RegistrationQuality::Reliable, "{r:?}");
    }
}
