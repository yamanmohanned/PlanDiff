//! Evidence layer rendering for the workspace and reports.

use crate::DiffLayers;
use plandiff_image::Gray;

pub type Rgba = image::RgbaImage;

pub const ADDED: [u8; 3] = [22, 160, 92];
pub const REMOVED: [u8; 3] = [214, 48, 49];
const COMMON: [u8; 3] = [72, 78, 88];
const UNCOVERED: [u8; 3] = [226, 230, 236];

/// Overlay: common ink grey, added green, removed red, uncompared area tinted.
pub fn render_overlay(layers: &DiffLayers, revised: &Gray) -> Rgba {
    let (w, h) = (revised.w, revised.h);
    let mut img = Rgba::from_pixel(w as u32, h as u32, image::Rgba([255, 255, 255, 255]));
    for i in 0..w * h {
        let c = if layers.added.data[i] != 0 {
            Some(ADDED)
        } else if layers.removed.data[i] != 0 {
            Some(REMOVED)
        } else if layers.ink_revised.data[i] != 0 || layers.ink_original.data[i] != 0 {
            Some(COMMON)
        } else if layers.coverage.data[i] == 0 {
            Some(UNCOVERED)
        } else {
            None
        };
        if let Some([r, g, b]) = c {
            img.as_mut()[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    img
}

/// Only change pixels, on a transparent background, for compositing.
pub fn render_changes_only(layers: &DiffLayers) -> Rgba {
    let (w, h) = (layers.added.w, layers.added.h);
    let mut img = Rgba::new(w as u32, h as u32);
    for i in 0..w * h {
        let c = if layers.added.data[i] != 0 {
            Some(ADDED)
        } else if layers.removed.data[i] != 0 {
            Some(REMOVED)
        } else {
            None
        };
        if let Some([r, g, b]) = c {
            img.as_mut()[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    img
}

/// Difference heatmap: drawing context faint, change pixels coloured by how
/// far they are from the nearest ink on the other revision.
pub fn render_heatmap(layers: &DiffLayers, tolerance_px: f64) -> Rgba {
    let (w, h) = (layers.added.w, layers.added.h);
    let mut img = Rgba::from_pixel(w as u32, h as u32, image::Rgba([20, 22, 26, 255]));
    for i in 0..w * h {
        let sep = if layers.raw_added.data[i] != 0 {
            Some(layers.separation_added.dist2[i].sqrt() as f64)
        } else if layers.raw_removed.data[i] != 0 {
            Some(layers.separation_removed.dist2[i].sqrt() as f64)
        } else {
            None
        };
        let px = match sep {
            Some(d) => {
                let t = ((d - tolerance_px) / (8.0 * tolerance_px)).clamp(0.0, 1.0);
                // amber -> red -> white-hot
                let r = 255.0;
                let g = 190.0 * (1.0 - t) + 40.0 * t;
                let b = 40.0 + 60.0 * t;
                [r as u8, g as u8, b as u8, 255]
            }
            None if layers.ink_revised.data[i] != 0 => [86, 92, 104, 255],
            None => continue,
        };
        img.as_mut()[i * 4..i * 4 + 4].copy_from_slice(&px);
    }
    img
}
