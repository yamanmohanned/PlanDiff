use serde::{Deserialize, Serialize};

/// A 2D point in pixel coordinates (x to the right, y downwards).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
    pub fn distance(&self, other: &Point) -> f64 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

/// Axis-aligned rectangle, `x0 <= x1`, `y0 <= y1`, in pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Rect {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Rect {
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Self {
        Self {
            x0: x0.min(x1),
            y0: y0.min(y1),
            x1: x0.max(x1),
            y1: y0.max(y1),
        }
    }
    pub fn width(&self) -> f64 {
        self.x1 - self.x0
    }
    pub fn height(&self) -> f64 {
        self.y1 - self.y0
    }
    pub fn area(&self) -> f64 {
        self.width().max(0.0) * self.height().max(0.0)
    }
    pub fn center(&self) -> Point {
        Point::new((self.x0 + self.x1) * 0.5, (self.y0 + self.y1) * 0.5)
    }
    pub fn inflate(&self, d: f64) -> Rect {
        Rect::new(self.x0 - d, self.y0 - d, self.x1 + d, self.y1 + d)
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.x0 <= o.x1 && o.x0 <= self.x1 && self.y0 <= o.y1 && o.y0 <= self.y1
    }
    pub fn intersection(&self, o: &Rect) -> Option<Rect> {
        let r = Rect {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        };
        (r.x0 <= r.x1 && r.y0 <= r.y1).then_some(r)
    }
    pub fn union(&self, o: &Rect) -> Rect {
        Rect {
            x0: self.x0.min(o.x0),
            y0: self.y0.min(o.y0),
            x1: self.x1.max(o.x1),
            y1: self.y1.max(o.y1),
        }
    }
    pub fn contains(&self, p: &Point) -> bool {
        p.x >= self.x0 && p.x <= self.x1 && p.y >= self.y0 && p.y <= self.y1
    }
    pub fn from_points(pts: &[Point]) -> Option<Rect> {
        let first = pts.first()?;
        let mut r = Rect::new(first.x, first.y, first.x, first.y);
        for p in &pts[1..] {
            r = r.union(&Rect::new(p.x, p.y, p.x, p.y));
        }
        Some(r)
    }
    pub fn corners(&self) -> [Point; 4] {
        [
            Point::new(self.x0, self.y0),
            Point::new(self.x1, self.y0),
            Point::new(self.x1, self.y1),
            Point::new(self.x0, self.y1),
        ]
    }
}

/// Similarity transform (uniform scale, rotation, translation):
///
/// ```text
/// x' = a*x - b*y + tx
/// y' = b*x + a*y + ty
/// ```
///
/// where `a = s*cos(theta)` and `b = s*sin(theta)`. Reflection is deliberately
/// not representable: drawings are never mirrored by presentation changes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SimilarityTransform {
    pub a: f64,
    pub b: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Default for SimilarityTransform {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl SimilarityTransform {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        tx: 0.0,
        ty: 0.0,
    };

    pub fn from_params(scale: f64, rotation_rad: f64, tx: f64, ty: f64) -> Self {
        Self {
            a: scale * rotation_rad.cos(),
            b: scale * rotation_rad.sin(),
            tx,
            ty,
        }
    }
    pub fn translation(tx: f64, ty: f64) -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            tx,
            ty,
        }
    }
    pub fn scaling(s: f64) -> Self {
        Self::from_params(s, 0.0, 0.0, 0.0)
    }
    /// Rotation by `theta` and uniform scale `s` about `center`.
    pub fn about(center: Point, scale: f64, rotation_rad: f64) -> Self {
        let r = Self::from_params(scale, rotation_rad, 0.0, 0.0);
        let c = r.apply(center);
        Self {
            tx: center.x - c.x,
            ty: center.y - c.y,
            ..r
        }
    }
    pub fn scale(&self) -> f64 {
        (self.a * self.a + self.b * self.b).sqrt()
    }
    pub fn rotation_rad(&self) -> f64 {
        self.b.atan2(self.a)
    }
    pub fn rotation_deg(&self) -> f64 {
        self.rotation_rad().to_degrees()
    }
    pub fn apply(&self, p: Point) -> Point {
        Point::new(
            self.a * p.x - self.b * p.y + self.tx,
            self.b * p.x + self.a * p.y + self.ty,
        )
    }
    /// `self.then(other)` maps `p` to `other.apply(self.apply(p))`.
    pub fn then(&self, other: &SimilarityTransform) -> SimilarityTransform {
        // other ∘ self
        let a = other.a * self.a - other.b * self.b;
        let b = other.b * self.a + other.a * self.b;
        let t = other.apply(Point::new(self.tx, self.ty));
        SimilarityTransform { a, b, tx: t.x, ty: t.y }
    }
    pub fn inverse(&self) -> SimilarityTransform {
        let d = self.a * self.a + self.b * self.b;
        let ia = self.a / d;
        let ib = -self.b / d;
        let inv = SimilarityTransform {
            a: ia,
            b: ib,
            tx: 0.0,
            ty: 0.0,
        };
        let t = inv.apply(Point::new(-self.tx, -self.ty));
        SimilarityTransform { tx: t.x, ty: t.y, ..inv }
    }
    pub fn apply_rect_bbox(&self, r: &Rect) -> Rect {
        let pts = r.corners().map(|p| self.apply(p));
        Rect::from_points(&pts).expect("four corners")
    }
    pub fn is_finite(&self) -> bool {
        self.a.is_finite() && self.b.is_finite() && self.tx.is_finite() && self.ty.is_finite()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_roundtrip() {
        let t = SimilarityTransform::from_params(1.7, 0.4, 12.0, -3.5);
        let p = Point::new(10.0, 20.0);
        let q = t.inverse().apply(t.apply(p));
        assert!(p.distance(&q) < 1e-9);
    }

    #[test]
    fn composition_order() {
        let a = SimilarityTransform::translation(5.0, 0.0);
        let b = SimilarityTransform::from_params(2.0, 0.0, 0.0, 0.0);
        let p = Point::new(1.0, 1.0);
        let q = a.then(&b).apply(p);
        assert!((q.x - 12.0).abs() < 1e-12 && (q.y - 2.0).abs() < 1e-12);
    }

    #[test]
    fn about_keeps_center_fixed() {
        let c = Point::new(50.0, 40.0);
        let t = SimilarityTransform::about(c, 1.3, 0.7);
        assert!(t.apply(c).distance(&c) < 1e-9);
    }
}
