/// 8-bit greyscale raster (0 = black ink, 255 = white paper).
#[derive(Clone, Debug, PartialEq)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

impl Gray {
    pub fn new(w: usize, h: usize, fill: u8) -> Self {
        Self { w, h, data: vec![fill; w * h] }
    }

    pub fn from_luma(img: &image::GrayImage) -> Self {
        Self {
            w: img.width() as usize,
            h: img.height() as usize,
            data: img.as_raw().clone(),
        }
    }

    pub fn from_dynamic(img: &image::DynamicImage) -> Self {
        // Composite transparent pixels onto white paper before converting.
        let rgba = img.to_rgba8();
        let (w, h) = (rgba.width() as usize, rgba.height() as usize);
        let mut data = Vec::with_capacity(w * h);
        for p in rgba.pixels() {
            let [r, g, b, a] = p.0;
            let lum = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
            let af = a as f32 / 255.0;
            data.push((lum * af + 255.0 * (1.0 - af)).round().clamp(0.0, 255.0) as u8);
        }
        Self { w, h, data }
    }

    pub fn to_luma(&self) -> image::GrayImage {
        image::GrayImage::from_raw(self.w as u32, self.h as u32, self.data.clone())
            .expect("buffer size matches dimensions")
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.w + x]
    }

    /// Bilinear sample; returns `None` outside the raster.
    #[inline]
    pub fn sample(&self, x: f64, y: f64) -> Option<f64> {
        if !(x >= 0.0 && y >= 0.0) || x > (self.w - 1) as f64 || y > (self.h - 1) as f64 {
            return None;
        }
        let x0 = x.floor() as usize;
        let y0 = y.floor() as usize;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let fx = x - x0 as f64;
        let fy = y - y0 as f64;
        let p00 = self.get(x0, y0) as f64;
        let p10 = self.get(x1, y0) as f64;
        let p01 = self.get(x0, y1) as f64;
        let p11 = self.get(x1, y1) as f64;
        Some(
            p00 * (1.0 - fx) * (1.0 - fy)
                + p10 * fx * (1.0 - fy)
                + p01 * (1.0 - fx) * fy
                + p11 * fx * fy,
        )
    }

    /// Box-filter downsample by an integer factor (area average).
    pub fn downsample(&self, factor: usize) -> Gray {
        if factor <= 1 {
            return self.clone();
        }
        let w = self.w.div_ceil(factor);
        let h = self.h.div_ceil(factor);
        let mut out = Gray::new(w, h, 255);
        for oy in 0..h {
            for ox in 0..w {
                let mut sum = 0u32;
                let mut n = 0u32;
                for y in oy * factor..((oy + 1) * factor).min(self.h) {
                    let row = &self.data[y * self.w..(y + 1) * self.w];
                    for &v in &row[ox * factor..((ox + 1) * factor).min(self.w)] {
                        sum += v as u32;
                        n += 1;
                    }
                }
                out.data[oy * w + ox] = (sum / n.max(1)) as u8;
            }
        }
        out
    }

    /// Bilinear resample to an arbitrary scale (used for DPI normalisation).
    pub fn resample(&self, scale: f64) -> Gray {
        if (scale - 1.0).abs() < 1e-9 {
            return self.clone();
        }
        let w = ((self.w as f64) * scale).round().max(1.0) as usize;
        let h = ((self.h as f64) * scale).round().max(1.0) as usize;
        if scale < 1.0 {
            // Pre-filter to avoid aliasing away thin lines.
            let f = (1.0 / scale).floor() as usize;
            if f >= 2 {
                let pre = self.downsample(f);
                return pre.resample(scale * f as f64);
            }
        }
        let mut out = Gray::new(w, h, 255);
        for y in 0..h {
            for x in 0..w {
                let sx = (x as f64 / scale).min((self.w - 1) as f64);
                let sy = (y as f64 / scale).min((self.h - 1) as f64);
                out.data[y * w + x] = self.sample(sx, sy).unwrap_or(255.0).round() as u8;
            }
        }
        out
    }

    /// Paper-tone estimate per pixel: max over `block`-sized tiles, smoothed
    /// over neighbouring tiles, bilinearly interpolated back to full size.
    pub fn background_estimate(&self, block: usize) -> Vec<u8> {
        let bw = self.w.div_ceil(block);
        let bh = self.h.div_ceil(block);
        let mut tiles = vec![0u8; bw * bh];
        for ty in 0..bh {
            for tx in 0..bw {
                let mut m = 0u8;
                for y in ty * block..((ty + 1) * block).min(self.h) {
                    let row = &self.data[y * self.w..(y + 1) * self.w];
                    for &v in &row[tx * block..((tx + 1) * block).min(self.w)] {
                        m = m.max(v);
                    }
                }
                tiles[ty * bw + tx] = m;
            }
        }
        // Tiles fully covered by ink (dense hatching) report a dark "background";
        // take the max over the 3x3 tile neighbourhood to recover paper tone.
        let mut smooth = vec![0u8; bw * bh];
        for ty in 0..bh {
            for tx in 0..bw {
                let mut m = 0u8;
                for dy in -1i64..=1 {
                    for dx in -1i64..=1 {
                        let x = tx as i64 + dx;
                        let y = ty as i64 + dy;
                        if x >= 0 && y >= 0 && (x as usize) < bw && (y as usize) < bh {
                            m = m.max(tiles[y as usize * bw + x as usize]);
                        }
                    }
                }
                smooth[ty * bw + tx] = m;
            }
        }
        use rayon::prelude::*;
        let mut out = vec![255u8; self.w * self.h];
        let half = block as f64 / 2.0;
        out.par_chunks_mut(self.w).enumerate().for_each(|(y, row)| {
            let fy = ((y as f64 - half) / block as f64).clamp(0.0, (bh - 1) as f64);
            let y0 = fy.floor() as usize;
            let y1 = (y0 + 1).min(bh - 1);
            let wy = fy - y0 as f64;
            for x in 0..self.w {
                let fx = ((x as f64 - half) / block as f64).clamp(0.0, (bw - 1) as f64);
                let x0 = fx.floor() as usize;
                let x1 = (x0 + 1).min(bw - 1);
                let wx = fx - x0 as f64;
                let v = smooth[y0 * bw + x0] as f64 * (1.0 - wx) * (1.0 - wy)
                    + smooth[y0 * bw + x1] as f64 * wx * (1.0 - wy)
                    + smooth[y1 * bw + x0] as f64 * (1.0 - wx) * wy
                    + smooth[y1 * bw + x1] as f64 * wx * wy;
                row[x] = v.round() as u8;
            }
        });
        out
    }
}
