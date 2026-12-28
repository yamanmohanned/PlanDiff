//! 2D FFT helpers, phase correlation and log-polar resampling.

use rustfft::num_complex::Complex32;
use rustfft::FftPlanner;

pub struct Fft2 {
    pub n: usize,
    fwd: std::sync::Arc<dyn rustfft::Fft<f32>>,
    inv: std::sync::Arc<dyn rustfft::Fft<f32>>,
}

impl Fft2 {
    pub fn new(n: usize) -> Self {
        let mut p = FftPlanner::new();
        Self { n, fwd: p.plan_fft_forward(n), inv: p.plan_fft_inverse(n) }
    }

    fn run(&self, data: &mut [Complex32], inverse: bool) {
        let n = self.n;
        let f = if inverse { &self.inv } else { &self.fwd };
        f.process(data); // rows (data is n*n contiguous rows)
        let mut col = vec![Complex32::new(0.0, 0.0); n];
        for x in 0..n {
            for y in 0..n {
                col[y] = data[y * n + x];
            }
            f.process(&mut col);
            for y in 0..n {
                data[y * n + x] = col[y];
            }
        }
    }

    pub fn forward(&self, img: &[f32]) -> Vec<Complex32> {
        let mut d: Vec<Complex32> = img.iter().map(|&v| Complex32::new(v, 0.0)).collect();
        self.run(&mut d, false);
        d
    }

    /// Phase correlation. Returns the shift `t` (with sub-pixel refinement) such
    /// that `b(x) ≈ a(x - t)`, and the normalised peak height.
    pub fn phase_correlate(&self, a: &[Complex32], b: &[Complex32]) -> ((f64, f64), f32) {
        let n = self.n;
        let mut r: Vec<Complex32> = b
            .iter()
            .zip(a)
            .map(|(fb, fa)| {
                let c = fb * fa.conj();
                let m = c.norm();
                if m > 1e-12 { c / m } else { Complex32::new(0.0, 0.0) }
            })
            .collect();
        self.run(&mut r, true);
        let vals: Vec<f32> = r.iter().map(|c| c.re / (n * n) as f32).collect();
        let (mut bi, mut bv) = (0usize, f32::MIN);
        for (i, &v) in vals.iter().enumerate() {
            if v > bv {
                bv = v;
                bi = i;
            }
        }
        let (px, py) = (bi % n, bi / n);
        let at = |x: isize, y: isize| -> f32 {
            let xx = x.rem_euclid(n as isize) as usize;
            let yy = y.rem_euclid(n as isize) as usize;
            vals[yy * n + xx]
        };
        let sub = |m: f32, c: f32, p: f32| -> f64 {
            let den = m - 2.0 * c + p;
            if den.abs() < 1e-12 { 0.0 } else { (0.5 * (m - p) / den).clamp(-0.5, 0.5) as f64 }
        };
        let (xi, yi) = (px as isize, py as isize);
        let dx = sub(at(xi - 1, yi), bv, at(xi + 1, yi));
        let dy = sub(at(xi, yi - 1), bv, at(xi, yi + 1));
        let wrap = |v: f64| if v > n as f64 / 2.0 { v - n as f64 } else { v };
        ((wrap(px as f64 + dx), wrap(py as f64 + dy)), bv)
    }
}

/// High-pass filtered log-magnitude spectrum resampled to log-polar coordinates.
/// Rows index angle over [0, pi), columns index log-radius over [0, ln(n/2)).
pub fn log_polar_spectrum(fft: &Fft2, spectrum: &[Complex32]) -> Vec<f32> {
    let n = fft.n;
    let half = n as f64 / 2.0;
    // Shifted log-magnitude with high-pass emphasis (Reddy & Chatterji, 1996).
    let mut mag = vec![0f32; n * n];
    for y in 0..n {
        for x in 0..n {
            let sx = (x + n / 2) % n;
            let sy = (y + n / 2) % n;
            let fx = (x as f64 - half) / n as f64;
            let fy = (y as f64 - half) / n as f64;
            let c = (std::f64::consts::PI * fx).cos() * (std::f64::consts::PI * fy).cos();
            let h = (1.0 - c) * (2.0 - c);
            mag[y * n + x] = ((1.0 + spectrum[sy * n + sx].norm() as f64).ln() * h) as f32;
        }
    }
    let log_base = half.ln() / n as f64;
    let mut lp = vec![0f32; n * n];
    for t in 0..n {
        let theta = std::f64::consts::PI * t as f64 / n as f64;
        let (s, c) = theta.sin_cos();
        for r in 0..n {
            let rad = (r as f64 * log_base).exp();
            let x = half + rad * c;
            let y = half - rad * s;
            lp[t * n + r] = bilinear(&mag, n, x, y);
        }
    }
    lp
}

/// Converts a log-polar phase-correlation shift into (rotation_rad, scale)
/// candidates mapping image A onto image B.
pub fn log_polar_shift_to_params(n: usize, shift: (f64, f64)) -> (f64, f64) {
    let half = n as f64 / 2.0;
    let log_base = half.ln() / n as f64;
    let rot = std::f64::consts::PI * shift.1 / n as f64;
    let scale = (-shift.0 * log_base).exp();
    (rot, scale)
}

fn bilinear(img: &[f32], n: usize, x: f64, y: f64) -> f32 {
    if x < 0.0 || y < 0.0 || x >= (n - 1) as f64 || y >= (n - 1) as f64 {
        return 0.0;
    }
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let fx = (x - x0 as f64) as f32;
    let fy = (y - y0 as f64) as f32;
    let p = |xx: usize, yy: usize| img[yy * n + xx];
    p(x0, y0) * (1.0 - fx) * (1.0 - fy) + p(x0 + 1, y0) * fx * (1.0 - fy) + p(x0, y0 + 1) * (1.0 - fx) * fy + p(x0 + 1, y0 + 1) * fx * fy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_correlation_recovers_shift() {
        let n = 64;
        let fft = Fft2::new(n);
        let mut a = vec![0f32; n * n];
        let mut b = vec![0f32; n * n];
        for (i, v) in a.iter_mut().enumerate() {
            let (x, y) = (i % n, i / n);
            if (10..20).contains(&x) && (12..30).contains(&y) || (x == 40 && y < 50) {
                *v = 1.0;
            }
        }
        // b(x) = a(x - t) with t = (5, -3)
        for y in 0..n {
            for x in 0..n {
                let sx = (x as isize - 5).rem_euclid(n as isize) as usize;
                let sy = (y as isize + 3).rem_euclid(n as isize) as usize;
                b[y * n + x] = a[sy * n + sx];
            }
        }
        let ((dx, dy), peak) = fft.phase_correlate(&fft.forward(&a), &fft.forward(&b));
        assert!((dx - 5.0).abs() < 0.2 && (dy + 3.0).abs() < 0.2, "{dx} {dy}");
        assert!(peak > 0.5);
    }
}
