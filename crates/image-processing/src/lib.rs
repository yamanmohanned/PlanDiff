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
pub fn ink_mask(gray: &Gray, contrast: u8) -> Mask {
    use rayon::prelude::*;
    let bg = gray.background_estimate(16);
    let c = contrast as i16;
    let data = gray.data.par_iter().zip(bg.par_iter()).map(|(&p, &b)| (b as i16 - p as i16 >= c) as u8).collect();
    Mask { w: gray.w, h: gray.h, data }
}
