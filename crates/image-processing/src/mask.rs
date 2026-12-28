use crate::distance_transform;

/// Binary mask stored as 0/1 bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

impl Mask {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, data: vec![0; w * h] }
    }
    pub fn filled(w: usize, h: usize) -> Self {
        Self { w, h, data: vec![1; w * h] }
    }
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.data[y * self.w + x] != 0
    }
    #[inline]
    pub fn set(&mut self, x: usize, y: usize, v: bool) {
        self.data[y * self.w + x] = v as u8;
    }
    pub fn count(&self) -> u64 {
        self.data.iter().map(|&v| v as u64).sum()
    }
    pub fn and(&self, o: &Mask) -> Mask {
        self.zip(o, |a, b| a & b)
    }
    pub fn or(&self, o: &Mask) -> Mask {
        self.zip(o, |a, b| a | b)
    }
    pub fn and_not(&self, o: &Mask) -> Mask {
        self.zip(o, |a, b| a & (1 - b))
    }
    fn zip(&self, o: &Mask, f: impl Fn(u8, u8) -> u8) -> Mask {
        assert_eq!((self.w, self.h), (o.w, o.h), "mask size mismatch");
        Mask {
            w: self.w,
            h: self.h,
            data: self.data.iter().zip(&o.data).map(|(&a, &b)| f(a, b)).collect(),
        }
    }

    /// Square-structuring-element erosion with radius `r` (separable).
    pub fn erode(&self, r: usize) -> Mask {
        self.separable(r, true)
    }
    /// Square-structuring-element dilation with radius `r` (separable).
    pub fn dilate(&self, r: usize) -> Mask {
        self.separable(r, false)
    }
    /// Morphological opening: removes specks smaller than the element.
    pub fn open(&self, r: usize) -> Mask {
        self.erode(r).dilate(r)
    }
    /// Euclidean-disk dilation of radius `r` using the exact distance transform.
    pub fn dilate_disk(&self, r: f64) -> Mask {
        let df = distance_transform(self);
        let r2 = (r * r) as f32;
        Mask {
            w: self.w,
            h: self.h,
            data: df.dist2.iter().map(|&d| (d <= r2) as u8).collect(),
        }
    }

    fn separable(&self, r: usize, erode: bool) -> Mask {
        if r == 0 {
            return self.clone();
        }
        let (w, h) = (self.w, self.h);
        let mut tmp = vec![0u8; w * h];
        // Horizontal pass using running counts.
        for y in 0..h {
            let row = &self.data[y * w..(y + 1) * w];
            let mut count = 0usize;
            // window [x-r, x+r]
            for x in 0..=r.min(w - 1) {
                count += row[x] as usize;
            }
            for x in 0..w {
                let lo = x.saturating_sub(r);
                let hi = (x + r).min(w - 1);
                let len = hi - lo + 1;
                tmp[y * w + x] = if erode {
                    // Out-of-bounds counts as background for erosion.
                    (count == 2 * r + 1 || (count == len && len == 2 * r + 1)) as u8
                } else {
                    (count > 0) as u8
                };
                if x + r + 1 < w {
                    count += row[x + r + 1] as usize;
                }
                if x >= r {
                    count -= row[x - r] as usize;
                }
            }
        }
        let mut out = vec![0u8; w * h];
        for x in 0..w {
            let mut count = 0usize;
            for y in 0..=r.min(h - 1) {
                count += tmp[y * w + x] as usize;
            }
            for y in 0..h {
                out[y * w + x] = if erode {
                    (count == 2 * r + 1) as u8
                } else {
                    (count > 0) as u8
                };
                if y + r + 1 < h {
                    count += tmp[(y + r + 1) * w + x] as usize;
                }
                if y >= r {
                    count -= tmp[(y - r) * w + x] as usize;
                }
            }
        }
        Mask { w, h, data: out }
    }

    /// OR-pool downsample by an integer factor (keeps thin lines visible).
    pub fn downsample_or(&self, f: usize) -> Mask {
        if f <= 1 {
            return self.clone();
        }
        let w = self.w.div_ceil(f);
        let h = self.h.div_ceil(f);
        let mut out = Mask::new(w, h);
        for y in 0..self.h {
            for x in 0..self.w {
                if self.data[y * self.w + x] != 0 {
                    out.data[(y / f) * w + x / f] = 1;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_removes_single_pixel_noise_but_keeps_lines() {
        let mut m = Mask::new(20, 20);
        m.set(3, 3, true);
        for x in 5..15 {
            for y in 10..13 {
                m.set(x, y, true);
            }
        }
        let o = m.open(1);
        assert!(!o.get(3, 3));
        assert!(o.get(10, 11));
    }

    #[test]
    fn dilate_then_contains_original() {
        let mut m = Mask::new(10, 10);
        m.set(5, 5, true);
        let d = m.dilate(2);
        assert!(d.get(3, 3) && d.get(7, 7) && !d.get(8, 8));
    }
}
