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

/// Blocked transpose of a `w x h` row-major buffer into `h x w`.
fn transpose<T: Copy + Default + Send + Sync>(src: &[T], w: usize, h: usize) -> Vec<T> {
    use rayon::prelude::*;
    const B: usize = 64;
    let mut dst = vec![T::default(); w * h];
    // Each output row block (B source columns) is written by one task.
    dst.par_chunks_mut(h * B).enumerate().for_each(|(bx, out)| {
        let x0 = bx * B;
        let x1 = (x0 + B).min(w);
        for y0 in (0..h).step_by(B) {
            let y1 = (y0 + B).min(h);
            for x in x0..x1 {
                let row = &mut out[(x - x0) * h..(x - x0 + 1) * h];
                for y in y0..y1 {
                    row[y] = src[y * w + x];
                }
            }
        }
    });
    dst
}

pub fn distance_transform(mask: &Mask) -> DistanceField {
    use rayon::prelude::*;
    let (w, h) = (mask.w, mask.h);
    // Pass 1 along columns, done on the transposed mask so memory is contiguous.
    let mt = transpose(&mask.data, w, h);
    let mut d1t = vec![0f32; w * h];
    let mut arg1t = vec![0u32; w * h];
    d1t.par_chunks_mut(h)
        .zip(arg1t.par_chunks_mut(h))
        .zip(mt.par_chunks(h))
        .for_each_init(
            || (vec![0f32; h], vec![0usize; h], vec![0usize; h], vec![0f32; h + 1]),
            |(f, arg, v, z), ((dcol, acol), mcol)| {
                for y in 0..h {
                    f[y] = if mcol[y] != 0 { 0.0 } else { INF };
                }
                dt1d(f, dcol, arg, v, z);
                for y in 0..h {
                    acol[y] = arg[y] as u32;
                }
            },
        );
    let d1 = transpose(&d1t, h, w);
    let row_of = transpose(&arg1t, h, w);
    drop((d1t, arg1t, mt));
    // Pass 2 along rows.
    let mut dist2 = vec![0f32; w * h];
    let mut nearest = vec![u32::MAX; w * h];
    dist2
        .par_chunks_mut(w)
        .zip(nearest.par_chunks_mut(w))
        .enumerate()
        .for_each_init(
            || (vec![0usize; w], vec![0usize; w], vec![0f32; w + 1]),
            |(arg, v, z), (y, (drow, nrow))| {
                let f = &d1[y * w..(y + 1) * w];
                dt1d(f, drow, arg, v, z);
                for x in 0..w {
                    if drow[x] < 1e19 {
                        let nx = arg[x];
                        let ny = row_of[y * w + nx] as usize;
                        nrow[x] = (ny * w + nx) as u32;
                    } else {
                        drow[x] = INF;
                    }
                }
            },
        );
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
