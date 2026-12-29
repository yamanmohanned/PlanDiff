//! Deterministic raster primitives used by registration and raster comparison.
//!
//! All buffers are row-major. Pixel (x, y) has its centre at (x + 0.5, y + 0.5)
//! is NOT assumed: integer pixel coordinates are used directly as sample
//! positions, consistently across every subsystem.

mod components;
mod distance;
mod gray;
mod mask;
mod warp;

pub use components::{connected_components, Component};
pub use distance::{distance_transform, DistanceField};
pub use gray::Gray;
pub use mask::Mask;
pub use warp::warp_similarity;

/// Extract an ink mask: pixels darker than the local background by at least
/// `contrast` grey levels. The background is estimated with a coarse max-filter
/// so that uneven paper tone, scan discoloration and dense hatching do not shift
/// the threshold.
///
/// Flat light tones (room colour fills, light poché) are not ink: a pixel lighter
/// than mid-grey whose 7 x 7 neighbourhood varies by at most `FILL_FLATNESS`
/// grey levels is treated as background. Without this, a fill near the contrast
/// threshold breaks up into noise under resampling or JPEG compression and is
/// reported as hundreds of false changes (found on a real coloured plan).
pub fn ink_mask(gray: &Gray, contrast: u8) -> Mask {
    use rayon::prelude::*;
    let bg = gray.background_estimate(16);
    let c = contrast as i16;
    let (lo, hi) = local_min_max(gray, 3);
    let data = gray
        .data
        .par_iter()
        .zip(bg.par_iter())
        .zip(lo.par_iter().zip(hi.par_iter()))
        .map(|((&p, &b), (&l, &h))| {
            let dark = b as i16 - p as i16 >= c;
            let flat_light_fill = p > FILL_MIN_TONE && h - l <= FILL_FLATNESS;
            (dark && !flat_light_fill) as u8
        })
        .collect();
    Mask { w: gray.w, h: gray.h, data }
}

/// Faint ink for hysteresis: pixels at least `contrast` darker than both the
/// paper and their own 5 x 5 neighbourhood's lightest pixel. A thin line that
/// resampling turned light grey qualifies; a flat colour fill does not, not
/// even next to text drawn on it (its neighbourhood's lightest pixel is the
/// fill itself), so new text on a coloured room is still found.
pub fn faint_ink_mask(gray: &Gray, contrast: u8) -> Mask {
    use rayon::prelude::*;
    let bg = gray.background_estimate(16);
    let c = contrast as i16;
    let (_, hi) = local_min_max(gray, 2);
    let data = gray
        .data
        .par_iter()
        .zip(bg.par_iter())
        .zip(hi.par_iter())
        .map(|((&p, &b), &h)| (b as i16 - p as i16 >= c && h as i16 - p as i16 >= c) as u8)
        .collect();
    Mask { w: gray.w, h: gray.h, data }
}

/// Tones above this (0 black, 255 white) can be fills rather than ink.
pub const FILL_MIN_TONE: u8 = 128;
/// Largest grey-level range in a 7 x 7 window for a region to count as a flat fill.
pub const FILL_FLATNESS: u8 = 28;

/// Per-pixel minimum and maximum over a (2r+1) x (2r+1) window (separable).
fn local_min_max(gray: &Gray, r: usize) -> (Vec<u8>, Vec<u8>) {
    use rayon::prelude::*;
    let (w, h) = (gray.w, gray.h);
    let mut rmin = vec![0u8; w * h];
    let mut rmax = vec![0u8; w * h];
    rmin.par_chunks_mut(w).zip(rmax.par_chunks_mut(w)).enumerate().for_each(|(y, (mn, mx))| {
        let row = &gray.data[y * w..(y + 1) * w];
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
            let s = &row[a..=b];
            mn[x] = *s.iter().min().unwrap();
            mx[x] = *s.iter().max().unwrap();
        }
    });
    let mut lo = vec![0u8; w * h];
    let mut hi = vec![0u8; w * h];
    lo.par_chunks_mut(w).zip(hi.par_chunks_mut(w)).enumerate().for_each(|(y, (l, hh))| {
        let (a, b) = (y.saturating_sub(r), (y + r).min(h - 1));
        for x in 0..w {
            let (mut m0, mut m1) = (255u8, 0u8);
            for yy in a..=b {
                m0 = m0.min(rmin[yy * w + x]);
                m1 = m1.max(rmax[yy * w + x]);
            }
            l[x] = m0;
            hh[x] = m1;
        }
    });
    (lo, hi)
}
