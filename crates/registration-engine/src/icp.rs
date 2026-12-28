//! Robust trimmed ICP on ink points against a distance field.

use plandiff_contracts::{Point, SimilarityTransform};
use plandiff_image::DistanceField;

/// Least-squares similarity (Umeyama 1991, 2D) from point pairs `p -> q`.
pub fn fit_similarity(pairs: &[(Point, Point)]) -> Option<SimilarityTransform> {
    if pairs.len() < 2 {
        return None;
    }
    let n = pairs.len() as f64;
    let (mut mpx, mut mpy, mut mqx, mut mqy) = (0.0, 0.0, 0.0, 0.0);
    for (p, q) in pairs {
        mpx += p.x;
        mpy += p.y;
        mqx += q.x;
        mqy += q.y;
    }
    mpx /= n;
    mpy /= n;
    mqx /= n;
    mqy /= n;
    let (mut sxx, mut sxy, mut var) = (0.0, 0.0, 0.0);
    for (p, q) in pairs {
        let (px, py) = (p.x - mpx, p.y - mpy);
        let (qx, qy) = (q.x - mqx, q.y - mqy);
        sxx += px * qx + py * qy;
        sxy += px * qy - py * qx;
        var += px * px + py * py;
    }
    if var < 1e-9 {
        return None;
    }
    let a = sxx / var;
    let b = sxy / var;
    let t = SimilarityTransform { a, b, tx: 0.0, ty: 0.0 }.apply(Point::new(mpx, mpy));
    let r = SimilarityTransform { a, b, tx: mqx - t.x, ty: mqy - t.y };
    r.is_finite().then_some(r)
}

pub fn fit_translation(pairs: &[(Point, Point)]) -> Option<SimilarityTransform> {
    if pairs.is_empty() {
        return None;
    }
    let n = pairs.len() as f64;
    let (sx, sy) = pairs.iter().fold((0.0, 0.0), |(sx, sy), (p, q)| (sx + q.x - p.x, sy + q.y - p.y));
    Some(SimilarityTransform::translation(sx / n, sy / n))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    Similarity,
    Translation,
}

/// Iteratively refine `t` so that `points` (source frame) land on the ink
/// represented by `field` (target frame). Correspondences farther than the
/// gate are rejected and only the closest `keep` fraction is used, so real
/// design changes do not pull the alignment.
/// Target ink for ICP: a distance field plus optional edge polarity classes.
pub struct Target<'a> {
    pub field: &'a DistanceField,
    pub classes: Option<&'a [u8]>,
}

/// Polarity class (1..=4) after rotating by `theta`.
#[inline]
fn rotate_class(c: u8, quarter_turns: i64) -> u8 {
    if c == 0 {
        return 0;
    }
    (((c as i64 - 1 + quarter_turns).rem_euclid(4)) + 1) as u8
}

#[allow(clippy::too_many_arguments)]
pub fn refine(
    points: &[Point],
    point_classes: Option<&[u8]>,
    target: &Target<'_>,
    mut t: SimilarityTransform,
    model: Model,
    gate_start: f64,
    gate_end: f64,
    keep: f64,
    max_iter: usize,
) -> SimilarityTransform {
    let mut pairs: Vec<(Point, Point, f32)> = Vec::with_capacity(points.len());
    for it in 0..max_iter {
        let frac = if max_iter > 1 { it as f64 / (max_iter - 1) as f64 } else { 1.0 };
        let gate = gate_start + (gate_end - gate_start) * frac.min(1.0);
        let gate2 = (gate * gate) as f32;
        pairs.clear();
        let field = target.field;
        let quarter = (t.rotation_rad() / std::f64::consts::FRAC_PI_2).round() as i64;
        for (k, &p) in points.iter().enumerate() {
            let q = t.apply(p);
            if let Some((nx, ny, d2)) = field.nearest_at(q.x, q.y) {
                if let (Some(pc), Some(tc)) = (point_classes, target.classes) {
                    let want = rotate_class(pc[k], quarter);
                    let have = tc[ny * field.w + nx];
                    if want != 0 && have != 0 && want != have {
                        continue;
                    }
                }
                if d2 <= gate2 {
                    pairs.push((p, Point::new(nx as f64, ny as f64), d2));
                }
            }
        }
        if pairs.len() < 8 {
            break;
        }
        pairs.sort_by(|a, b| a.2.total_cmp(&b.2));
        let k = ((pairs.len() as f64) * keep).ceil() as usize;
        let sel: Vec<(Point, Point)> = pairs[..k.max(2)].iter().map(|(p, q, _)| (*p, *q)).collect();
        // Pairs map p -> nearest target pixel. Fit the update relative to the
        // current estimate (target = t(p) + residual), solving for the full map.
        let fitted = match model {
            Model::Similarity => fit_similarity(&sel),
            Model::Translation => fit_translation(&sel),
        };
        let Some(next) = fitted else { break };
        let moved = sel
            .iter()
            .take(64)
            .map(|(p, _)| next.apply(*p).distance(&t.apply(*p)))
            .fold(0.0, f64::max);
        t = next;
        if moved < 0.005 && frac >= 1.0 {
            break;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn umeyama_exact() {
        let truth = SimilarityTransform::from_params(1.25, -0.3, 7.0, 4.0);
        let pts = [Point::new(0.0, 0.0), Point::new(10.0, 3.0), Point::new(-4.0, 8.0), Point::new(5.0, -6.0)];
        let pairs: Vec<_> = pts.iter().map(|&p| (p, truth.apply(p))).collect();
        let t = fit_similarity(&pairs).unwrap();
        for p in pts {
            assert!(t.apply(p).distance(&truth.apply(p)) < 1e-9);
        }
    }
}
