use crate::Mask;
use plandiff_contracts::Rect;

/// One 8-connected component of a mask.
#[derive(Clone, Debug)]
pub struct Component {
    pub label: u32,
    pub pixels: u32,
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
    pub sum_x: f64,
    pub sum_y: f64,
}

impl Component {
    pub fn bounds(&self) -> Rect {
        Rect::new(self.x0 as f64, self.y0 as f64, (self.x1 + 1) as f64, (self.y1 + 1) as f64)
    }
    pub fn centroid(&self) -> (f64, f64) {
        (self.sum_x / self.pixels as f64, self.sum_y / self.pixels as f64)
    }
}

/// Label 8-connected components. Returns per-pixel labels (0 = background,
/// components numbered from 1) and component statistics.
pub fn connected_components(mask: &Mask) -> (Vec<u32>, Vec<Component>) {
    let (w, h) = (mask.w, mask.h);
    let mut labels = vec![0u32; w * h];
    let mut comps = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..w * h {
        if mask.data[start] == 0 || labels[start] != 0 {
            continue;
        }
        let label = comps.len() as u32 + 1;
        let mut c = Component {
            label,
            pixels: 0,
            x0: usize::MAX,
            y0: usize::MAX,
            x1: 0,
            y1: 0,
            sum_x: 0.0,
            sum_y: 0.0,
        };
        labels[start] = label;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            c.pixels += 1;
            c.x0 = c.x0.min(x);
            c.y0 = c.y0.min(y);
            c.x1 = c.x1.max(x);
            c.y1 = c.y1.max(y);
            c.sum_x += x as f64;
            c.sum_y += y as f64;
            let ylo = y.saturating_sub(1);
            let yhi = (y + 1).min(h - 1);
            let xlo = x.saturating_sub(1);
            let xhi = (x + 1).min(w - 1);
            for ny in ylo..=yhi {
                for nx in xlo..=xhi {
                    let j = ny * w + nx;
                    if mask.data[j] != 0 && labels[j] == 0 {
                        labels[j] = label;
                        stack.push(j);
                    }
                }
            }
        }
        comps.push(c);
    }
    (labels, comps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_diagonal_as_connected() {
        let mut m = Mask::new(5, 5);
        m.set(0, 0, true);
        m.set(1, 1, true);
        m.set(4, 4, true);
        let (_, comps) = connected_components(&m);
        assert_eq!(comps.len(), 2);
        assert_eq!(comps[0].pixels, 2);
    }
}
