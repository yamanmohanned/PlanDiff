use crate::Mask;

const INF: f32 = 1e20;

/// Exact squared Euclidean distance transform with nearest-feature indices
/// (Felzenszwalb & Huttenlocher, 2012, "Distance Transforms of Sampled Functions").
#[derive(Clone, Debug)]
pub struct DistanceField {
    pub w: usize,
    pub h: usize,
    /// Squared distance to the nearest set pixel (`>= 1e19` when the mask is empty).
    pub dist2: Vec<f32>,
    /// Linear index of the nearest set pixel, `u32::MAX` when none exists.
    pub nearest: Vec<u32>,
}

impl DistanceField {
    #[inline]
    pub fn dist(&self, x: usize, y: usize) -> f32 {
        self.dist2[y * self.w + x].sqrt()
    }
    /// Distance at a real-valued position (nearest pixel); `None` when outside.
    #[inline]
    pub fn dist_at(&self, x: f64, y: f64) -> Option<f32> {
        let xi = x.round();
        let yi = y.round();
        if xi < 0.0 || yi < 0.0 || xi >= self.w as f64 || yi >= self.h as f64 {
            return None;
        }
        Some(self.dist(xi as usize, yi as usize))
    }
    /// Nearest set pixel to a real-valued position.
    #[inline]
    pub fn nearest_at(&self, x: f64, y: f64) -> Option<(usize, usize, f32)> {
        let xi = x.round();
        let yi = y.round();
        if xi < 0.0 || yi < 0.0 || xi >= self.w as f64 || yi >= self.h as f64 {
            return None;
        }
        let i = yi as usize * self.w + xi as usize;
        let n = self.nearest[i];
        if n == u32::MAX {
            return None;
        }
        Some((n as usize % self.w, n as usize / self.w, self.dist2[i]))
    }
}

fn dt1d(f: &[f32], d: &mut [f32], arg: &mut [usize], v: &mut [usize], z: &mut [f32]) {
    let n = f.len();
    let mut k = 0usize;
    v[0] = 0;
    z[0] = -INF;
    z[1] = INF;
    for q in 1..n {
        loop {
            let p = v[k];
            let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * q as f32 - 2.0 * p as f32);
            if s <= z[k] && k > 0 {
                k -= 1;
                continue;
            }
            if s <= z[k] {
                // k == 0: replace the first parabola.
                v[0] = q;
                z[0] = -INF;
                z[1] = INF;
                break;
            }
            k += 1;
            v[k] = q;
            z[k] = s;
            z[k + 1] = INF;
            break;
        }
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let p = v[k];
        let dq = q as f32 - p as f32;
        d[q] = dq * dq + f[p];
        arg[q] = p;
    }
}

pub fn distance_transform(mask: &Mask) -> DistanceField {
    let (w, h) = (mask.w, mask.h);
    let mut dist2 = vec![INF; w * h];
    let mut row_of = vec![0u32; w * h];
    let n = w.max(h);
    let mut f = vec![0f32; n];
    let mut d = vec![0f32; n];
    let mut arg = vec![0usize; n];
    let mut v = vec![0usize; n];
    let mut z = vec![0f32; n + 1];

    // Pass 1: columns.
    for x in 0..w {
        for y in 0..h {
            f[y] = if mask.data[y * w + x] != 0 { 0.0 } else { INF };
        }
        dt1d(&f[..h], &mut d[..h], &mut arg[..h], &mut v[..h], &mut z[..h + 1]);
        for y in 0..h {
            dist2[y * w + x] = d[y];
            row_of[y * w + x] = arg[y] as u32;
        }
    }
    // Pass 2: rows.
    let mut nearest = vec![u32::MAX; w * h];
    for y in 0..h {
        f[..w].copy_from_slice(&dist2[y * w..(y + 1) * w]);
        dt1d(&f[..w], &mut d[..w], &mut arg[..w], &mut v[..w], &mut z[..w + 1]);
        for x in 0..w {
            let i = y * w + x;
            dist2[i] = d[x];
            if d[x] < 1e19 {
                let nx = arg[x];
                let ny = row_of[y * w + nx] as usize;
                nearest[i] = (ny * w + nx) as u32;
            } else {
                dist2[i] = INF;
            }
        }
    }
    DistanceField { w, h, dist2, nearest }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn brute(mask: &Mask, x: usize, y: usize) -> f32 {
        let mut best = INF;
        for yy in 0..mask.h {
            for xx in 0..mask.w {
                if mask.get(xx, yy) {
                    let d = ((xx as f32 - x as f32).powi(2) + (yy as f32 - y as f32).powi(2)) as f32;
                    best = best.min(d);
                }
            }
        }
        best
    }

    proptest! {
        #[test]
        fn matches_brute_force(w in 1usize..24, h in 1usize..24, seed in any::<u64>()) {
            let mut m = Mask::new(w, h);
            let mut s = seed;
            for i in 0..w * h {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                if (s >> 59) == 0 { m.data[i] = 1; }
            }
            let df = distance_transform(&m);
            for y in 0..h {
                for x in 0..w {
                    let b = brute(&m, x, y);
                    let got = df.dist2[y * w + x];
                    if b >= 1e19 {
                        prop_assert!(got >= 1e19);
                        prop_assert_eq!(df.nearest[y * w + x], u32::MAX);
                    } else {
                        prop_assert!((b - got).abs() < 1e-3, "({x},{y}) brute {b} got {got}");
                        let n = df.nearest[y * w + x] as usize;
                        prop_assert_eq!(m.data[n], 1);
                        let (nx, ny) = (n % w, n / w);
                        let dn = (nx as f32 - x as f32).powi(2) + (ny as f32 - y as f32).powi(2);
                        prop_assert!((dn - b).abs() < 1e-3);
                    }
                }
            }
        }
    }
}
