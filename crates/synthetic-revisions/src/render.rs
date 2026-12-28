//! Rasterization (tiny-skia) and vector PDF export of scenes.

use crate::scene::{Prim, Scene};
use plandiff_contracts::SimilarityTransform;
use plandiff_image::Gray;
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// Render `scene` into a `w x h` raster. `t` maps sheet units to output pixels;
/// `stroke_scale` multiplies every line weight (presentation-only changes).
pub fn rasterize(scene: &Scene, t: &SimilarityTransform, w: u32, h: u32, stroke_scale: f32) -> Gray {
    let mut pm = Pixmap::new(w, h).expect("non-zero raster");
    pm.fill(tiny_skia::Color::WHITE);
    let ts = Transform::from_row(t.a as f32, t.b as f32, -t.b as f32, t.a as f32, t.tx as f32, t.ty as f32);
    let mut ink = Paint::default();
    ink.set_color_rgba8(0, 0, 0, 255);
    ink.anti_alias = true;
    let mut paper = Paint::default();
    paper.set_color_rgba8(255, 255, 255, 255);
    paper.anti_alias = true;
    for el in &scene.elements {
        for p in &el.prims {
            let stroke = |wd: f32| Stroke { width: wd * stroke_scale, ..Default::default() };
            match *p {
                Prim::Line { x0, y0, x1, y1, w } => {
                    let mut pb = PathBuilder::new();
                    pb.move_to(x0, y0);
                    pb.line_to(x1, y1);
                    if let Some(path) = pb.finish() {
                        pm.stroke_path(&path, &ink, &stroke(w), ts, None);
                    }
                }
                Prim::Arc { cx, cy, r, a0, a1, w } => {
                    let mut pb = PathBuilder::new();
                    let n = 24;
                    for i in 0..=n {
                        let a = a0 + (a1 - a0) * i as f32 / n as f32;
                        let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
                        if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
                    }
                    if let Some(path) = pb.finish() {
                        pm.stroke_path(&path, &ink, &stroke(w), ts, None);
                    }
                }
                Prim::Circle { cx, cy, r, w, fill } => {
                    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
                        if fill {
                            pm.fill_path(&path, &ink, FillRule::Winding, ts, None);
                        } else {
                            pm.stroke_path(&path, &ink, &stroke(w), ts, None);
                        }
                    }
                }
                Prim::Rect { x, y, rw, rh, w, fill } => {
                    if let Some(r) = tiny_skia::Rect::from_xywh(x, y, rw, rh) {
                        let path = PathBuilder::from_rect(r);
                        if fill {
                            pm.fill_path(&path, &ink, FillRule::Winding, ts, None);
                        } else {
                            pm.stroke_path(&path, &ink, &stroke(w), ts, None);
                        }
                    }
                }
                Prim::Erase { x, y, rw, rh } => {
                    if let Some(r) = tiny_skia::Rect::from_xywh(x, y, rw, rh) {
                        pm.fill_path(&PathBuilder::from_rect(r), &paper, FillRule::Winding, ts, None);
                    }
                }
            }
        }
    }
    let mut g = Gray::new(w as usize, h as usize, 255);
    for (i, px) in pm.pixels().iter().enumerate() {
        let c = px.demultiply();
        g.data[i] = ((c.red() as u32 * 2126 + c.green() as u32 * 7152 + c.blue() as u32 * 722) / 10000) as u8;
    }
    g
}

/// Export `scene` as a single-page vector PDF. Sheet units are pixels at
/// `units_dpi`; the PDF page uses points (1/72 in), so the page renders back
/// to the same raster at `units_dpi`.
pub fn to_pdf(scene: &Scene, units_dpi: f32) -> Vec<u8> {
    let k = 72.0 / units_dpi;
    let page_h = scene.height * k;
    let mut c = String::new();
    c.push_str("1 J 1 j 0 g 0 G\n");
    // Flip y: PDF origin is bottom-left.
    let p = |x: f32, y: f32| (x * k, page_h - y * k);
    for el in &scene.elements {
        for prim in &el.prims {
            match *prim {
                Prim::Line { x0, y0, x1, y1, w } => {
                    let (a, b) = (p(x0, y0), p(x1, y1));
                    c.push_str(&format!("{:.3} w {:.3} {:.3} m {:.3} {:.3} l S\n", w * k, a.0, a.1, b.0, b.1));
                }
                Prim::Arc { cx, cy, r, a0, a1, w } => {
                    let n = 24;
                    c.push_str(&format!("{:.3} w ", w * k));
                    for i in 0..=n {
                        let a = a0 + (a1 - a0) * i as f32 / n as f32;
                        let q = p(cx + r * a.cos(), cy + r * a.sin());
                        c.push_str(&format!("{:.3} {:.3} {} ", q.0, q.1, if i == 0 { "m" } else { "l" }));
                    }
                    c.push_str("S\n");
                }
                Prim::Circle { cx, cy, r, w, fill } => {
                    let n = 32;
                    c.push_str(&format!("{:.3} w ", w * k));
                    for i in 0..=n {
                        let a = std::f32::consts::TAU * i as f32 / n as f32;
                        let q = p(cx + r * a.cos(), cy + r * a.sin());
                        c.push_str(&format!("{:.3} {:.3} {} ", q.0, q.1, if i == 0 { "m" } else { "l" }));
                    }
                    c.push_str(if fill { "h f\n" } else { "h S\n" });
                }
                Prim::Rect { x, y, rw, rh, w, fill } => {
                    let q = p(x, y + rh);
                    c.push_str(&format!("{:.3} w {:.3} {:.3} {:.3} {:.3} re {}\n", w * k, q.0, q.1, rw * k, rh * k, if fill { "f" } else { "S" }));
                }
                Prim::Erase { x, y, rw, rh } => {
                    let q = p(x, y + rh);
                    c.push_str(&format!("1 g {:.3} {:.3} {:.3} {:.3} re f 0 g\n", q.0, q.1, rw * k, rh * k));
                }
            }
        }
    }
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Contents 4 0 R /Resources << >> >>",
            scene.width * k,
            page_h
        ),
        format!("<< /Length {} >>\nstream\n{}endstream", c.len(), c),
    ];
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", objs.len() + 1, xref).as_bytes());
    out
}
