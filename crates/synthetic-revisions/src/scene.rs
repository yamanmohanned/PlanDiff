//! Scene model: drawing elements built from primitives, in sheet units
//! (1 unit = 1 pixel at 150 DPI).

use crate::font;
use plandiff_contracts::Rect;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Prim {
    Line { x0: f32, y0: f32, x1: f32, y1: f32, w: f32 },
    /// Arc from angle `a0` to `a1` (radians, image coordinates).
    Arc { cx: f32, cy: f32, r: f32, a0: f32, a1: f32, w: f32 },
    Circle { cx: f32, cy: f32, r: f32, w: f32, fill: bool },
    Rect { x: f32, y: f32, rw: f32, rh: f32, w: f32, fill: bool },
    /// Paper-coloured fill (wall openings).
    Erase { x: f32, y: f32, rw: f32, rh: f32 },
}

impl Prim {
    pub fn bbox(&self) -> Rect {
        match *self {
            Prim::Line { x0, y0, x1, y1, w } => Rect::new(x0 as f64, y0 as f64, x1 as f64, y1 as f64).inflate(w as f64 / 2.0 + 1.0),
            Prim::Arc { cx, cy, r, w, .. } | Prim::Circle { cx, cy, r, w, .. } => {
                Rect::new((cx - r) as f64, (cy - r) as f64, (cx + r) as f64, (cy + r) as f64).inflate(w as f64 / 2.0 + 1.0)
            }
            Prim::Rect { x, y, rw, rh, w, .. } => Rect::new(x as f64, y as f64, (x + rw) as f64, (y + rh) as f64).inflate(w as f64 / 2.0 + 1.0),
            Prim::Erase { x, y, rw, rh } => Rect::new(x as f64, y as f64, (x + rw) as f64, (y + rh) as f64),
        }
    }
    pub fn translated(&self, dx: f32, dy: f32) -> Prim {
        match *self {
            Prim::Line { x0, y0, x1, y1, w } => Prim::Line { x0: x0 + dx, y0: y0 + dy, x1: x1 + dx, y1: y1 + dy, w },
            Prim::Arc { cx, cy, r, a0, a1, w } => Prim::Arc { cx: cx + dx, cy: cy + dy, r, a0, a1, w },
            Prim::Circle { cx, cy, r, w, fill } => Prim::Circle { cx: cx + dx, cy: cy + dy, r, w, fill },
            Prim::Rect { x, y, rw, rh, w, fill } => Prim::Rect { x: x + dx, y: y + dy, rw, rh, w, fill },
            Prim::Erase { x, y, rw, rh } => Prim::Erase { x: x + dx, y: y + dy, rw, rh },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ElementKind {
    Frame,
    TitleBlock,
    TitleText,
    GridLine,
    ExteriorWall,
    InteriorWall,
    Window,
    Dimension,
    DimensionText,
    RoomLabel,
    Furniture,
    Column,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub id: u32,
    pub kind: ElementKind,
    pub prims: Vec<Prim>,
    /// Text content for text elements (used to build changed text).
    pub text: Option<String>,
}

impl Element {
    pub fn bbox(&self) -> Rect {
        let mut it = self.prims.iter().filter(|p| !matches!(p, Prim::Erase { .. })).map(|p| p.bbox());
        let first = it.next().unwrap_or_default();
        it.fold(first, |a, b| a.union(&b))
    }
    pub fn translated(&self, dx: f32, dy: f32) -> Element {
        Element { prims: self.prims.iter().map(|p| p.translated(dx, dy)).collect(), ..self.clone() }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub width: f32,
    pub height: f32,
    pub elements: Vec<Element>,
}

/// Stroke text with the built-in font. `h` is the cap height.
pub fn text_prims(s: &str, x: f32, y: f32, h: f32, w: f32) -> Vec<Prim> {
    let k = h / 6.0;
    let mut out = Vec::new();
    for (i, c) in s.chars().enumerate() {
        let ox = x + i as f32 * font::ADVANCE * k;
        for stroke in font::glyph(c.to_ascii_uppercase()) {
            for seg in stroke.windows(2) {
                out.push(Prim::Line {
                    x0: ox + seg[0].0 * k,
                    y0: y + seg[0].1 * k,
                    x1: ox + seg[1].0 * k,
                    y1: y + seg[1].1 * k,
                    w,
                });
            }
        }
    }
    out
}

pub fn text_width(s: &str, h: f32) -> f32 {
    (s.chars().count() as f32 * font::ADVANCE - 1.6) * h / 6.0
}
