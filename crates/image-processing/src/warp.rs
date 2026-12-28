use crate::{Gray, Mask};
use plandiff_contracts::{Point, SimilarityTransform};

/// Resample `src` into a `dst_w x dst_h` frame using `src_to_dst`.
///
/// Returns the warped raster (paper-white outside the source) and a coverage
/// mask marking destination pixels whose pre-image lies inside the source.
pub fn warp_similarity(
    src: &Gray,
    src_to_dst: &SimilarityTransform,
    dst_w: usize,
    dst_h: usize,
) -> (Gray, Mask) {
    use rayon::prelude::*;
    let inv = src_to_dst.inverse();
    let mut out = Gray::new(dst_w, dst_h, 255);
    let mut cov = Mask::new(dst_w, dst_h);
    out.data
        .par_chunks_mut(dst_w)
        .zip(cov.data.par_chunks_mut(dst_w))
        .enumerate()
        .for_each(|(y, (orow, crow))| {
            // Incremental evaluation of the inverse transform along the row.
            let p0 = inv.apply(Point::new(0.0, y as f64));
            let (dx, dy) = (inv.a, inv.b);
            for x in 0..dst_w {
                let sx = p0.x + dx * x as f64;
                let sy = p0.y + dy * x as f64;
                if let Some(v) = src.sample(sx, sy) {
                    orow[x] = v.round() as u8;
                    crow[x] = 1;
                }
            }
        });
    (out, cov)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_warp_is_lossless() {
        let mut g = Gray::new(8, 6, 255);
        g.data[13] = 0;
        let (w, c) = warp_similarity(&g, &SimilarityTransform::IDENTITY, 8, 6);
        assert_eq!(w, g);
        assert_eq!(c.count(), 48);
    }

    #[test]
    fn translation_moves_pixels_and_coverage() {
        let mut g = Gray::new(8, 8, 255);
        g.data[2 * 8 + 2] = 0;
        let (w, c) = warp_similarity(&g, &SimilarityTransform::translation(3.0, 1.0), 8, 8);
        assert_eq!(w.get(5, 3), 0);
        assert!(!c.get(0, 0));
        assert!(c.get(7, 7));
    }
}
