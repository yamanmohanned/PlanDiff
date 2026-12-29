//! Synthetic architectural revision pairs with exact ground truth.
//!
//! A seeded generator builds a floor-plan sheet (frame, title block, grid,
//! walls with doors and windows, dimensions, room labels, furniture), applies
//! known design changes, then applies presentation changes (DPI, rotation,
//! translation, line weight, crop) and degradation (noise, tint, JPEG).
//! Ground-truth change boxes are reported in the revised raster's frame.

mod font;
pub mod render;
pub mod scene;

use plandiff_contracts::{Rect, SimilarityTransform};
use plandiff_image::Gray;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use scene::{text_prims, text_width, Element, ElementKind as K, Prim, Scene};
use serde::{Deserialize, Serialize};

/// Sheet units are pixels at this resolution.
pub const UNITS_DPI: f32 = 150.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TruthKind {
    Added,
    Removed,
    Moved,
    TextChanged,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TruthChange {
    pub kind: TruthKind,
    pub description: String,
    /// Bounds in the revised raster's pixel frame.
    pub bounds: Rect,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Presentation {
    /// Output resolution of the revised sheet relative to the original.
    pub scale: f64,
    pub rotation_deg: f64,
    pub translate: (f64, f64),
    /// Rotate by a quarter turn (portrait export of a landscape sheet).
    pub quarter_turn: bool,
    pub stroke_scale: f32,
    /// Fraction of the sheet width cropped from the right edge.
    pub crop_right: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Degradation {
    pub noise_sigma: f32,
    pub speckle: f32,
    pub tint: f32,
    pub jpeg_quality: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairSpec {
    pub seed: u64,
    pub width: f32,
    pub height: f32,
    pub changes: usize,
    pub presentation: Presentation,
    pub degradation: Degradation,
}

impl PairSpec {
    pub fn clean(seed: u64, changes: usize) -> Self {
        Self {
            seed,
            width: 1754.0,
            height: 1240.0,
            changes,
            presentation: Presentation { scale: 1.0, stroke_scale: 1.0, ..Default::default() },
            degradation: Degradation::default(),
        }
    }
}

pub struct Pair {
    pub original_scene: Scene,
    pub revised_scene: Scene,
    pub original: Gray,
    pub revised: Gray,
    /// Exact map from original raster pixels to revised raster pixels.
    pub truth_transform: SimilarityTransform,
    pub truth: Vec<TruthChange>,
}

const LABELS: &[&str] = &["LIVING", "KITCHEN", "BED 1", "BED 2", "BATH", "STORE", "OFFICE", "HALL", "DINING", "STUDY", "WC", "LOBBY"];

struct Builder {
    rng: ChaCha8Rng,
    next_id: u32,
    elements: Vec<Element>,
}

impl Builder {
    fn push(&mut self, kind: K, prims: Vec<Prim>, text: Option<String>) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.elements.push(Element { id, kind, prims, text });
        id
    }
}

#[derive(Clone, Copy)]
struct Room {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

fn split(rng: &mut ChaCha8Rng, r: Room, depth: u32, rooms: &mut Vec<Room>, walls: &mut Vec<(f32, f32, f32, f32)>) {
    let (w, h) = (r.x1 - r.x0, r.y1 - r.y0);
    let min = 190.0;
    if depth == 0 || (w < 2.0 * min && h < 2.0 * min) {
        rooms.push(r);
        return;
    }
    let vertical = if w >= 2.0 * min && h >= 2.0 * min { w >= h } else { w >= 2.0 * min };
    let f = rng.gen_range(0.38..0.62);
    if vertical {
        let x = (r.x0 + w * f).round();
        walls.push((x, r.y0, x, r.y1));
        split(rng, Room { x1: x, ..r }, depth - 1, rooms, walls);
        split(rng, Room { x0: x, ..r }, depth - 1, rooms, walls);
    } else {
        let y = (r.y0 + h * f).round();
        walls.push((r.x0, y, r.x1, y));
        split(rng, Room { y1: y, ..r }, depth - 1, rooms, walls);
        split(rng, Room { y0: y, ..r }, depth - 1, rooms, walls);
    }
}

fn interior_wall_prims(rng: &mut ChaCha8Rng, (x0, y0, x1, y1): (f32, f32, f32, f32), with_door: bool) -> Vec<Prim> {
    let t = 5.0;
    let mut p = vec![Prim::Line { x0, y0, x1, y1, w: t }];
    let len = (x1 - x0).abs().max((y1 - y0).abs());
    if with_door && len > 140.0 {
        let d = 44.0;
        let pos = rng.gen_range(30.0..(len - d - 30.0));
        if x0 == x1 {
            let y = y0.min(y1) + pos;
            p.push(Prim::Erase { x: x0 - t, y, rw: 2.0 * t, rh: d });
            p.push(Prim::Line { x0, y0: y, x1: x0 + d, y1: y, w: 1.5 });
            p.push(Prim::Arc { cx: x0, cy: y, r: d, a0: 0.0, a1: std::f32::consts::FRAC_PI_2, w: 1.0 });
        } else {
            let x = x0.min(x1) + pos;
            p.push(Prim::Erase { x, y: y0 - t, rw: d, rh: 2.0 * t });
            p.push(Prim::Line { x0: x, y0, x1: x, y1: y0 - d, w: 1.5 });
            p.push(Prim::Arc { cx: x, cy: y0, r: d, a0: -std::f32::consts::FRAC_PI_2, a1: 0.0, w: 1.0 });
        }
    }
    p
}

fn furniture_prims(rng: &mut ChaCha8Rng, cx: f32, cy: f32) -> Vec<Prim> {
    if rng.gen_bool(0.5) {
        // Table with four chairs.
        let mut p = vec![Prim::Rect { x: cx - 30.0, y: cy - 18.0, rw: 60.0, rh: 36.0, w: 1.5, fill: false }];
        for (dx, dy) in [(-18.0, -27.0), (18.0, -27.0), (-18.0, 27.0), (18.0, 27.0)] {
            p.push(Prim::Circle { cx: cx + dx, cy: cy + dy, r: 7.0, w: 1.2, fill: false });
        }
        p
    } else {
        // Bed with pillow line.
        vec![
            Prim::Rect { x: cx - 32.0, y: cy - 48.0, rw: 64.0, rh: 96.0, w: 1.5, fill: false },
            Prim::Line { x0: cx - 32.0, y0: cy - 30.0, x1: cx + 32.0, y1: cy - 30.0, w: 1.2 },
            Prim::Rect { x: cx - 24.0, y: cy - 44.0, rw: 48.0, rh: 11.0, w: 1.0, fill: false },
        ]
    }
}

/// Build the original sheet.
pub fn generate_scene(seed: u64, width: f32, height: f32) -> Scene {
    let mut b = Builder { rng: ChaCha8Rng::seed_from_u64(seed), next_id: 1, elements: vec![] };
    // Frame and title block.
    b.push(K::Frame, vec![Prim::Rect { x: 25.0, y: 25.0, rw: width - 50.0, rh: height - 50.0, w: 3.0, fill: false }], None);
    let (tx, ty) = (width - 345.0, height - 190.0);
    b.push(
        K::TitleBlock,
        vec![
            Prim::Rect { x: tx, y: ty, rw: 320.0, rh: 165.0, w: 2.0, fill: false },
            Prim::Line { x0: tx, y0: ty + 55.0, x1: tx + 320.0, y1: ty + 55.0, w: 1.2 },
            Prim::Line { x0: tx, y0: ty + 110.0, x1: tx + 320.0, y1: ty + 110.0, w: 1.2 },
            Prim::Line { x0: tx + 200.0, y0: ty + 110.0, x1: tx + 200.0, y1: ty + 165.0, w: 1.2 },
        ],
        None,
    );
    b.push(K::TitleText, text_prims("PLANDIFF TEST", tx + 15.0, ty + 18.0, 20.0, 2.0), Some("PLANDIFF TEST".into()));
    let sheet = format!("A-{}", 100 + b.rng.gen_range(1..90));
    b.push(K::TitleText, text_prims(&sheet, tx + 15.0, ty + 72.0, 22.0, 2.0), Some(sheet));
    b.push(K::TitleText, text_prims("REV A", tx + 215.0, ty + 128.0, 18.0, 1.8), Some("REV A".into()));
    b.push(K::TitleText, text_prims("SCALE 1-100", tx + 15.0, ty + 128.0, 14.0, 1.4), Some("SCALE 1-100".into()));

    // Building footprint.
    let fx0 = 170.0;
    let fy0 = 190.0;
    let fx1 = (width - 400.0).max(fx0 + 500.0);
    let fy1 = height - 150.0;
    let mut rooms = Vec::new();
    let mut walls = Vec::new();
    let depth = b.rng.gen_range(3..=4);
    split(&mut b.rng, Room { x0: fx0, y0: fy0, x1: fx1, y1: fy1 }, depth, &mut rooms, &mut walls);

    // Structural grid (thin lines with bubbles).
    let cols = 4;
    for i in 0..cols {
        let x = fx0 + (fx1 - fx0) * i as f32 / (cols - 1) as f32;
        let label = ((b'A' + i as u8) as char).to_string();
        let mut p = vec![Prim::Line { x0: x, y0: fy0 - 95.0, x1: x, y1: fy1 + 30.0, w: 0.8 }, Prim::Circle { cx: x, cy: fy0 - 115.0, r: 18.0, w: 1.2, fill: false }];
        p.extend(text_prims(&label, x - 5.0, fy0 - 122.0, 14.0, 1.4));
        b.push(K::GridLine, p, Some(label));
    }
    // Columns at grid / footprint intersections.
    for i in 0..cols {
        let x = fx0 + (fx1 - fx0) * i as f32 / (cols - 1) as f32;
        for y in [fy0, fy1] {
            b.push(K::Column, vec![Prim::Rect { x: x - 9.0, y: y - 9.0, rw: 18.0, rh: 18.0, w: 0.0, fill: true }], None);
        }
    }
    // Exterior walls with windows.
    let ext = [(fx0, fy0, fx1, fy0), (fx1, fy0, fx1, fy1), (fx1, fy1, fx0, fy1), (fx0, fy1, fx0, fy0)];
    for (x0, y0, x1, y1) in ext {
        let mut p = vec![Prim::Line { x0, y0, x1, y1, w: 9.0 }];
        let len = (x1 - x0).abs().max((y1 - y0).abs());
        let n = b.rng.gen_range(1..=3);
        for k in 0..n {
            let pos = len * (k as f32 + 0.5) / n as f32 + b.rng.gen_range(-20.0..20.0);
            let ww = 70.0;
            if y0 == y1 {
                let x = x0.min(x1) + pos - ww / 2.0;
                p.push(Prim::Erase { x, y: y0 - 6.0, rw: ww, rh: 12.0 });
                for o in [-4.0, 0.0, 4.0] {
                    p.push(Prim::Line { x0: x, y0: y0 + o, x1: x + ww, y1: y0 + o, w: 1.0 });
                }
            } else {
                let y = y0.min(y1) + pos - ww / 2.0;
                p.push(Prim::Erase { x: x0 - 6.0, y, rw: 12.0, rh: ww });
                for o in [-4.0, 0.0, 4.0] {
                    p.push(Prim::Line { x0: x0 + o, y0: y, x1: x0 + o, y1: y + ww, w: 1.0 });
                }
            }
        }
        b.push(K::ExteriorWall, p, None);
    }
    for w in &walls {
        let door = b.rng.gen_bool(0.8);
        let p = interior_wall_prims(&mut b.rng, *w, door);
        b.push(K::InteriorWall, p, None);
    }
    // Dimensions along the top edge between grid lines.
    for i in 0..cols - 1 {
        let xa = fx0 + (fx1 - fx0) * i as f32 / (cols - 1) as f32;
        let xb = fx0 + (fx1 - fx0) * (i + 1) as f32 / (cols - 1) as f32;
        let y = fy0 - 50.0;
        let p = vec![
            Prim::Line { x0: xa, y0: y, x1: xb, y1: y, w: 0.9 },
            Prim::Line { x0: xa - 6.0, y0: y + 6.0, x1: xa + 6.0, y1: y - 6.0, w: 1.4 },
            Prim::Line { x0: xb - 6.0, y0: y + 6.0, x1: xb + 6.0, y1: y - 6.0, w: 1.4 },
        ];
        b.push(K::Dimension, p, None);
        let val = format!("{}", ((xb - xa) * 25.4 / UNITS_DPI * 100.0).round() as i64 * 10);
        let tw = text_width(&val, 13.0);
        b.push(K::DimensionText, text_prims(&val, (xa + xb) / 2.0 - tw / 2.0, y - 22.0, 13.0, 1.3), Some(val));
    }
    // Room labels and furniture.
    let mut labels: Vec<&str> = LABELS.to_vec();
    for r in &rooms {
        let (cx, cy) = ((r.x0 + r.x1) / 2.0, (r.y0 + r.y1) / 2.0);
        let idx = b.rng.gen_range(0..labels.len());
        let label = labels.swap_remove(idx.min(labels.len() - 1)).to_string();
        if labels.is_empty() {
            labels = LABELS.to_vec();
        }
        let tw = text_width(&label, 16.0);
        b.push(K::RoomLabel, text_prims(&label, cx - tw / 2.0, r.y0 + 22.0, 16.0, 1.6), Some(label));
        if (r.x1 - r.x0) > 170.0 && (r.y1 - r.y0) > 190.0 && b.rng.gen_bool(0.6) {
            let p = furniture_prims(&mut b.rng, cx, cy + 20.0);
            b.push(K::Furniture, p, None);
        }
    }
    Scene { width, height, elements: b.elements }
}

/// Apply `n` random, non-overlapping design changes. Returns the revised
/// scene and truth boxes in sheet units.
pub fn apply_changes(scene: &Scene, seed: u64, n: usize) -> (Scene, Vec<(TruthKind, String, Rect)>) {
    let mut rng = ChaCha8Rng::seed_from_u64(seed ^ 0x9E37_79B9_7F4A_7C15);
    let mut s = scene.clone();
    let mut truth: Vec<(TruthKind, String, Rect)> = Vec::new();
    let mut next_id = s.elements.iter().map(|e| e.id).max().unwrap_or(0) + 1;
    let free = |truth: &Vec<(TruthKind, String, Rect)>, r: &Rect| truth.iter().all(|(_, _, t)| !t.inflate(30.0).intersects(r));
    let mut attempts = 0;
    while truth.len() < n && attempts < 400 {
        attempts += 1;
        let op = rng.gen_range(0..8);
        match op {
            0 => {
                // Remove an interior wall.
                let idx: Vec<usize> = (0..s.elements.len()).filter(|&i| s.elements[i].kind == K::InteriorWall).collect();
                if idx.len() < 2 {
                    continue;
                }
                let i = idx[rng.gen_range(0..idx.len())];
                let bb = s.elements[i].bbox();
                if free(&truth, &bb) {
                    s.elements.remove(i);
                    truth.push((TruthKind::Removed, "interior wall removed".into(), bb));
                }
            }
            1 => {
                // Add a partition wall inside a free area.
                let fr = s.elements.iter().find(|e| e.kind == K::ExteriorWall).map(|_| ()).is_some();
                if !fr {
                    continue;
                }
                let x = rng.gen_range(260.0..(s.width - 520.0));
                let y = rng.gen_range(260.0..(s.height - 260.0));
                let len = rng.gen_range(90.0..200.0);
                let prims = if rng.gen_bool(0.5) {
                    vec![Prim::Line { x0: x, y0: y, x1: x + len, y1: y, w: 5.0 }]
                } else {
                    vec![Prim::Line { x0: x, y0: y, x1: x, y1: y + len, w: 5.0 }]
                };
                let el = Element { id: next_id, kind: K::InteriorWall, prims, text: None };
                let bb = el.bbox();
                if free(&truth, &bb) && clear_of_ink(&s, &bb.inflate(12.0)) {
                    next_id += 1;
                    s.elements.push(el);
                    truth.push((TruthKind::Added, "partition wall added".into(), bb));
                }
            }
            2 => {
                // Move an interior wall perpendicular to itself.
                let idx: Vec<usize> = (0..s.elements.len()).filter(|&i| s.elements[i].kind == K::InteriorWall).collect();
                if idx.is_empty() {
                    continue;
                }
                let i = idx[rng.gen_range(0..idx.len())];
                let Prim::Line { x0, x1, .. } = s.elements[i].prims[0] else { continue };
                let d = rng.gen_range(18.0..40.0) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                let (dx, dy) = if x0 == x1 { (d, 0.0) } else { (0.0, d) };
                let moved = s.elements[i].translated(dx, dy);
                let bb = s.elements[i].bbox().union(&moved.bbox());
                if free(&truth, &bb) {
                    s.elements[i] = moved;
                    truth.push((TruthKind::Moved, format!("interior wall moved {d:.0} units"), bb));
                }
            }
            3 => {
                // Remove a furniture symbol.
                let idx: Vec<usize> = (0..s.elements.len()).filter(|&i| s.elements[i].kind == K::Furniture).collect();
                if idx.is_empty() {
                    continue;
                }
                let i = idx[rng.gen_range(0..idx.len())];
                let bb = s.elements[i].bbox();
                if free(&truth, &bb) {
                    s.elements.remove(i);
                    truth.push((TruthKind::Removed, "furniture removed".into(), bb));
                }
            }
            4 => {
                // Add a furniture symbol in a clear spot.
                let cx = rng.gen_range(260.0..(s.width - 520.0));
                let cy = rng.gen_range(300.0..(s.height - 300.0));
                let el = Element { id: next_id, kind: K::Furniture, prims: furniture_prims(&mut rng, cx, cy), text: None };
                let bb = el.bbox();
                if free(&truth, &bb) && clear_of_ink(&s, &bb.inflate(12.0)) {
                    next_id += 1;
                    s.elements.push(el);
                    truth.push((TruthKind::Added, "furniture added".into(), bb));
                }
            }
            5 => {
                // Change a dimension value.
                let idx: Vec<usize> = (0..s.elements.len()).filter(|&i| s.elements[i].kind == K::DimensionText).collect();
                if idx.is_empty() {
                    continue;
                }
                let i = idx[rng.gen_range(0..idx.len())];
                let old = s.elements[i].text.clone().unwrap_or_default();
                let mut v: i64 = old.parse().unwrap_or(1000);
                v += rng.gen_range(1..=9) * 50 * if rng.gen_bool(0.5) { 1 } else { -1 };
                let new = format!("{v}");
                let bb_old = s.elements[i].bbox();
                let x = bb_old.x0 as f32 + 1.0 + 0.65;
                let y = bb_old.y0 as f32 + 1.0 + 0.65;
                let el = Element { id: s.elements[i].id, kind: K::DimensionText, prims: text_prims(&new, x, y, 13.0, 1.3), text: Some(new.clone()) };
                let bb = bb_old.union(&el.bbox());
                if free(&truth, &bb) && new != old {
                    s.elements[i] = el;
                    truth.push((TruthKind::TextChanged, format!("dimension {old} -> {new}"), bb));
                }
            }
            6 => {
                // Rename a room.
                let idx: Vec<usize> = (0..s.elements.len()).filter(|&i| s.elements[i].kind == K::RoomLabel).collect();
                if idx.is_empty() {
                    continue;
                }
                let i = idx[rng.gen_range(0..idx.len())];
                let old = s.elements[i].text.clone().unwrap_or_default();
                let new = LABELS[rng.gen_range(0..LABELS.len())].to_string();
                if new == old {
                    continue;
                }
                let bb_old = s.elements[i].bbox();
                let cx = ((bb_old.x0 + bb_old.x1) / 2.0) as f32;
                let tw = text_width(&new, 16.0);
                let y = bb_old.y0 as f32 + 1.0 + 0.8;
                let el = Element { id: s.elements[i].id, kind: K::RoomLabel, prims: text_prims(&new, cx - tw / 2.0, y, 16.0, 1.6), text: Some(new.clone()) };
                let bb = bb_old.union(&el.bbox());
                if free(&truth, &bb) {
                    s.elements[i] = el;
                    truth.push((TruthKind::TextChanged, format!("room label {old} -> {new}"), bb));
                }
            }
            _ => {
                // Revision letter in the title block.
                let Some(i) = s.elements.iter().position(|e| e.text.as_deref() == Some("REV A")) else { continue };
                let bb_old = s.elements[i].bbox();
                let x = bb_old.x0 as f32 + 1.0 + 0.9;
                let y = bb_old.y0 as f32 + 1.0 + 0.9;
                let el = Element { id: s.elements[i].id, kind: K::TitleText, prims: text_prims("REV B", x, y, 18.0, 1.8), text: Some("REV B".into()) };
                let bb = bb_old.union(&el.bbox());
                if free(&truth, &bb) {
                    s.elements[i] = el;
                    truth.push((TruthKind::TextChanged, "revision letter A -> B".into(), bb));
                }
            }
        }
    }
    (s, truth)
}

/// True when no ink primitive of `scene` touches `r`.
fn clear_of_ink(scene: &Scene, r: &Rect) -> bool {
    scene.elements.iter().all(|e| {
        e.prims.iter().all(|p| match p {
            Prim::Erase { .. } => true,
            // Frame rectangle bbox covers the whole sheet; test its edges instead.
            Prim::Rect { x, y, rw, rh, fill: false, .. } if *rw > 600.0 => {
                let edges = [
                    Rect::new(*x as f64, *y as f64, (*x + *rw) as f64, *y as f64),
                    Rect::new(*x as f64, (*y + *rh) as f64, (*x + *rw) as f64, (*y + *rh) as f64),
                    Rect::new(*x as f64, *y as f64, *x as f64, (*y + *rh) as f64),
                    Rect::new((*x + *rw) as f64, *y as f64, (*x + *rw) as f64, (*y + *rh) as f64),
                ];
                edges.iter().all(|e| !e.inflate(3.0).intersects(r))
            }
            other => !line_touches(other, r),
        })
    })
}

fn line_touches(p: &Prim, r: &Rect) -> bool {
    match *p {
        Prim::Line { x0, y0, x1, y1, w } => {
            // Sample along the segment.
            let n = (((x1 - x0).abs() + (y1 - y0).abs()) / 4.0).ceil().max(1.0) as usize;
            (0..=n).any(|i| {
                let t = i as f32 / n as f32;
                let (x, y) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
                r.inflate(w as f64).contains(&plandiff_contracts::Point::new(x as f64, y as f64))
            })
        }
        _ => p.bbox().intersects(r),
    }
}

fn degrade(g: &mut Gray, d: &Degradation, seed: u64) {
    let mut rng = ChaCha8Rng::seed_from_u64(seed ^ 0xD1B5_4A32_D192_ED03);
    let (w, h) = (g.w, g.h);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = g.data[i] as f32;
            if d.tint > 0.0 {
                // Paper discolouration: darker towards one corner.
                let t = d.tint * (0.5 * x as f32 / w as f32 + 0.5 * y as f32 / h as f32);
                v = v * (1.0 - t);
            }
            if d.noise_sigma > 0.0 {
                let u1: f32 = rng.gen_range(1e-6..1.0);
                let u2: f32 = rng.gen();
                v += d.noise_sigma * (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos();
            }
            if d.speckle > 0.0 && rng.gen::<f32>() < d.speckle {
                v = if rng.gen_bool(0.5) { 30.0 } else { 255.0 };
            }
            g.data[i] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    if let Some(q) = d.jpeg_quality {
        let mut buf = Vec::new();
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, q);
        if g.to_luma().write_with_encoder(enc).is_ok() {
            if let Ok(img) = image::load_from_memory(&buf) {
                *g = Gray::from_dynamic(&img);
            }
        }
    }
}

/// Presentation transform from sheet units to revised raster pixels, and the
/// revised raster size.
pub fn presentation_transform(spec: &PairSpec) -> (SimilarityTransform, u32, u32) {
    let p = &spec.presentation;
    let s = if p.scale > 0.0 { p.scale } else { 1.0 };
    let (w, h) = (spec.width as f64 * s, spec.height as f64 * s);
    let c = plandiff_contracts::Point::new(w / 2.0, h / 2.0);
    let mut t = SimilarityTransform::scaling(s)
        .then(&SimilarityTransform::about(c, 1.0, p.rotation_deg.to_radians()))
        .then(&SimilarityTransform::translation(p.translate.0 * s, p.translate.1 * s));
    let (mut ow, mut oh) = (w, h);
    if p.quarter_turn {
        // Rotate 90 degrees clockwise into a portrait frame.
        t = t.then(&SimilarityTransform::from_params(1.0, std::f64::consts::FRAC_PI_2, h, 0.0));
        std::mem::swap(&mut ow, &mut oh);
    }
    let ow = (ow * (1.0 - p.crop_right.clamp(0.0, 0.8))).round();
    (t, ow as u32, oh.round() as u32)
}

pub fn generate_pair(spec: &PairSpec) -> Pair {
    let original_scene = generate_scene(spec.seed, spec.width, spec.height);
    let (revised_scene, truth_units) = apply_changes(&original_scene, spec.seed, spec.changes);
    let original = render::rasterize(&original_scene, &SimilarityTransform::IDENTITY, spec.width as u32, spec.height as u32, 1.0);
    let (t, w, h) = presentation_transform(spec);
    let stroke = if spec.presentation.stroke_scale > 0.0 { spec.presentation.stroke_scale } else { 1.0 };
    let mut revised = render::rasterize(&revised_scene, &t, w, h, stroke * t.scale() as f32);
    degrade(&mut revised, &spec.degradation, spec.seed);
    // The rasterizer samples pixel centres at (i + 0.5); express the truth in
    // the integer pixel-index convention used by every PlanDiff engine.
    let to_index = SimilarityTransform::translation(0.5, 0.5).then(&t).then(&SimilarityTransform::translation(-0.5, -0.5));
    let frame = Rect::new(0.0, 0.0, w as f64, h as f64);
    let truth = truth_units
        .into_iter()
        .filter_map(|(kind, description, r)| {
            let b = t.apply_rect_bbox(&r);
            // Changes entirely outside the revised raster cannot be detected.
            let vis = b.intersection(&frame)?;
            (vis.area() >= 0.5 * b.area()).then_some(TruthChange { kind, description, bounds: vis })
        })
        .collect();
    Pair { original_scene, revised_scene, original, revised, truth_transform: to_index, truth }
}

/// A pair of drawing sets for sheet-matching tests: the revised set revises
/// every sheet, drops sheet `drop`, adds one new sheet and is reordered.
pub struct SetPair {
    pub original_pdf: Vec<u8>,
    pub revised_pdf: Vec<u8>,
    /// True pairs (original page, revised page).
    pub pairs: Vec<(u32, u32)>,
    pub dropped_original: u32,
    pub added_revised: u32,
}

pub fn generate_set_pair(seed: u64, sheets: usize, drop: usize, native_text: bool) -> SetPair {
    let (w, h) = (1754.0, 1240.0);
    let originals: Vec<Scene> = (0..sheets).map(|i| generate_scene(seed + i as u64, w, h)).collect();
    let mut revised: Vec<(Option<u32>, Scene)> = originals
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != drop)
        .map(|(i, s)| (Some(i as u32), apply_changes(s, seed * 7 + i as u64, 3).0))
        .collect();
    revised.push((None, generate_scene(seed + 1000, w, h)));
    // Deterministic reorder: reverse, then rotate.
    revised.reverse();
    let k = 2.min(revised.len().saturating_sub(1));
    revised.rotate_left(k);
    let o = render::PdfOptions { native_text, equivalent_rewrite: false };
    let original_pdf = render::to_pdf_set(&originals, UNITS_DPI, o);
    let revised_pdf = render::to_pdf_set(&revised.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>(), UNITS_DPI, o);
    let pairs = revised.iter().enumerate().filter_map(|(j, (i, _))| i.map(|i| (i, j as u32))).collect();
    let added_revised = revised.iter().position(|(i, _)| i.is_none()).unwrap_or(0) as u32;
    SetPair { original_pdf, revised_pdf, pairs, dropped_original: drop as u32, added_revised }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic() {
        let a = generate_pair(&PairSpec::clean(7, 4));
        let b = generate_pair(&PairSpec::clean(7, 4));
        assert_eq!(a.revised, b.revised);
        assert_eq!(a.truth.len(), 4);
    }

    #[test]
    fn pdf_has_header_and_trailer() {
        let s = generate_scene(3, 800.0, 600.0);
        let pdf = render::to_pdf(&s, UNITS_DPI);
        assert!(pdf.starts_with(b"%PDF-1.7"));
        assert!(pdf.ends_with(b"%%EOF\n"));
    }
}
