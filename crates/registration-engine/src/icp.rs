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
/// Target ink for ICP: an edge distance field plus optional normal angles.
pub struct Target<'a> {
    pub field: &'a DistanceField,
    pub angles: Option<&'a [u8]>,
}

fn solve4(m: &mut [[f64; 5]; 4]) -> Option<[f64; 4]> {
    for c in 0..4 {
        let piv = (c..4).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))?;
        if m[piv][c].abs() < 1e-12 {
            return None;
        }
        m.swap(c, piv);
        for r in 0..4 {
            if r != c {
                let f = m[r][c] / m[c][c];
                for k in c..5 {
                    m[r][k] -= f * m[c][k];
                }
            }
        }
    }
    Some([m[0][4] / m[0][0], m[1][4] / m[1][1], m[2][4] / m[2][2], m[3][4] / m[3][3]])
}

/// Iteratively refine `t` so that `points` (source frame) land on the target
/// edges. With angles, residuals are measured along the target edge normal
/// (point-to-line), which lets long lines slide along themselves and keeps
/// insensitive correspondences from pinning a wrong solution. Correspondences
/// beyond the gate are rejected and the rest are Huber-weighted, so real design
/// changes do not pull the alignment.
#[allow(clippy::too_many_arguments)]
pub fn refine(
    points: &[Point],
    point_angles: Option<&[u8]>,
    target: &Target<'_>,
    mut t: SimilarityTransform,
    model: Model,
    gate_start: f64,
    gate_end: f64,
    max_iter: usize,
) -> SimilarityTransform {
    let field = target.field;
    for it in 0..max_iter {
        let frac = if max_iter > 1 { it as f64 / (max_iter - 1) as f64 } else { 1.0 };
        let gate = gate_start + (gate_end - gate_start) * frac.min(1.0);
        let gate2 = (gate * gate) as f32;
        let rot = t.rotation_rad();
        // Normal equations for parameters [a, b, tx, ty].
        let mut m = [[0f64; 5]; 4];
        let mut used = 0usize;
        for (k, &p) in points.iter().enumerate() {
            let q = t.apply(p);
            let Some((nx, ny, d2)) = field.nearest_at(q.x, q.y) else { continue };
            if d2 > gate2 {
                continue;
            }
            let ti = ny * field.w + nx;
            let mut normal: Option<(f64, f64)> = None;
            if let (Some(pa), Some(ta)) = (point_angles, target.angles) {
                let (sa, ta) = (pa[k], ta[ti]);
                if sa != crate::NO_ANGLE && ta != crate::NO_ANGLE {
                    let want = crate::decode_angle(sa) + rot;
                    let have = crate::decode_angle(ta);
                    let mut dlt = (have - want).rem_euclid(std::f64::consts::TAU);
                    if dlt > std::f64::consts::PI {
                        dlt -= std::f64::consts::TAU;
                    }
                    if dlt.abs() > 70f64.to_radians() {
                        continue; // opposite side of a stroke
                    }
                    normal = Some((have.cos(), have.sin()));
                }
            }
            let (tx, ty) = (nx as f64, ny as f64);
            // Rows of the linear model T(p) = J * [a, b, tx, ty].
            let jx = [p.x, -p.y, 1.0, 0.0];
            let jy = [p.y, p.x, 0.0, 1.0];
            let mut add = |row: [f64; 4], target_v: f64, w: f64| {
                for r in 0..4 {
                    for c in 0..4 {
                        m[r][c] += w * row[r] * row[c];
                    }
                    m[r][4] += w * row[r] * target_v;
                }
            };
            match normal {
                Some((cx, cy)) => {
                    let row = [cx * jx[0] + cy * jy[0], cx * jx[1] + cy * jy[1], cx, cy];
                    let res = cx * (q.x - tx) + cy * (q.y - ty);
                    let w = if res.abs() <= 1.0 { 1.0 } else { 1.0 / res.abs() };
                    add(row, cx * tx + cy * ty, w);
                }
                None => {
                    let res = ((d2 as f64).sqrt()).max(1e-9);
                    let w = if res <= 1.0 { 1.0 } else { 1.0 / res };
                    add(jx, tx, w);
                    add(jy, ty, w);
                }
            }
            used += 1;
        }
        if used < 12 {
            break;
        }
        let next = match model {
            Model::Similarity => {
                // Mild ridge towards the current estimate keeps degenerate
                // (single-direction) configurations stable.
                let cur = [t.a, t.b, t.tx, t.ty];
                let lam = 1e-6 * (m[0][0] + m[1][1] + m[2][2] + m[3][3]) / 4.0;
                for i in 0..4 {
                    m[i][i] += lam;
                    m[i][4] += lam * cur[i];
                }
                match solve4(&mut m) {
                    Some([a, b, tx, ty]) => SimilarityTransform { a, b, tx, ty },
                    None => break,
                }
            }
            Model::Translation => {
                // Fix a, b at the current rotation/scale; solve the 2x2 system.
                let (a, b) = (t.a, t.b);
                let r0 = m[2][4] - m[2][0] * a - m[2][1] * b;
                let r1 = m[3][4] - m[3][0] * a - m[3][1] * b;
                let det = m[2][2] * m[3][3] - m[2][3] * m[3][2];
                if det.abs() < 1e-12 {
                    break;
                }
                let tx = (r0 * m[3][3] - m[2][3] * r1) / det;
                let ty = (m[2][2] * r1 - m[3][2] * r0) / det;
                SimilarityTransform { a, b, tx, ty }
            }
        };
        if !next.is_finite() {
            break;
        }
        let moved = points
            .iter()
            .step_by((points.len() / 64).max(1))
            .map(|p| next.apply(*p).distance(&t.apply(*p)))
            .fold(0.0, f64::max);
        t = next;
        if moved < 0.002 && frac >= 1.0 {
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
