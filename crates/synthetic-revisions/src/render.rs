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

/// How a scene is serialised into PDF.
#[derive(Debug, Clone, Copy, Default)]
pub struct PdfOptions {
    /// Write labels, dimensions and title text as real PDF text (Helvetica)
    /// instead of stroked outlines.
    pub native_text: bool,
    /// Serialise the same geometry differently: reversed element order,
    /// reversed and split lines, rectangles as four lines, reversed arcs.
    pub equivalent_rewrite: bool,
}

/// Export `scene` as a single-page vector PDF. Sheet units are pixels at
/// `units_dpi`; the PDF page uses points (1/72 in), so the page renders back
/// to the same raster at `units_dpi`.
pub fn to_pdf(scene: &Scene, units_dpi: f32) -> Vec<u8> {
    to_pdf_with(scene, units_dpi, PdfOptions::default())
}

fn rewrite(p: &Prim) -> Vec<Prim> {
    match *p {
        Prim::Line { x0, y0, x1, y1, w } => {
            let (mx, my) = (x0 + (x1 - x0) * 0.37, y0 + (y1 - y0) * 0.37);
            vec![Prim::Line { x0: x1, y0: y1, x1: mx, y1: my, w }, Prim::Line { x0: mx, y0: my, x1: x0, y1: y0, w }]
        }
        Prim::Arc { cx, cy, r, a0, a1, w } => vec![Prim::Arc { cx, cy, r, a0: a1, a1: a0, w }],
        Prim::Rect { x, y, rw, rh, w, fill: false } => vec![
            Prim::Line { x0: x, y0: y + rh, x1: x, y1: y, w },
            Prim::Line { x0: x + rw, y0: y + rh, x1: x, y1: y + rh, w },
            Prim::Line { x0: x + rw, y0: y, x1: x + rw, y1: y + rh, w },
            Prim::Line { x0: x, y0: y, x1: x + rw, y1: y, w },
        ],
        _ => vec![p.clone()],
    }
}

/// Content stream of one page and its size in points.
fn page_content(scene: &Scene, units_dpi: f32, opts: PdfOptions) -> (String, f32, f32) {
    use crate::scene::ElementKind as K;
    let k = 72.0 / units_dpi;
    let page_h = scene.height * k;
    let mut c = String::new();
    c.push_str("1 J 1 j 0 g 0 G\n");
    // Flip y: PDF origin is bottom-left.
    let p = |x: f32, y: f32| (x * k, page_h - y * k);
    // Painting order is kept (paper-coloured fills must stay after the ink
    // they cover); only the serialisation of each primitive changes, and runs
    // of ink primitives between fills are emitted in reverse.
    for el in &scene.elements {
        if opts.native_text && matches!(el.kind, K::TitleText | K::DimensionText | K::RoomLabel) {
            if let Some(text) = &el.text {
                // Recover the stroke text box: left edge, cap top and cap height.
                let (mut x0, mut y0, mut y1) = (f32::MAX, f32::MAX, f32::MIN);
                for prim in &el.prims {
                    if let Prim::Line { x0: a, y0: b, x1: c2, y1: d, .. } = *prim {
                        x0 = x0.min(a).min(c2);
                        y0 = y0.min(b).min(d);
                        y1 = y1.max(b).max(d);
                    }
                }
                let cap = (y1 - y0).max(1.0);
                let size = cap / 0.718 * k;
                let o = p(x0, y1);
                c.push_str(&format!("BT /F1 {size:.3} Tf {:.3} {:.3} Td ({}) Tj ET\n", o.0, o.1, text.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)")));
                continue;
            }
        }
        let prims: Vec<Prim> = if opts.equivalent_rewrite {
            let mut out = Vec::new();
            for run in el.prims.split_inclusive(|p| matches!(p, Prim::Erase { .. })) {
                let (ink, erase) = match run.last() {
                    Some(Prim::Erase { .. }) => (&run[..run.len() - 1], Some(run[run.len() - 1].clone())),
                    _ => (run, None),
                };
                out.extend(ink.iter().rev().flat_map(rewrite));
                out.extend(erase);
            }
            out
        } else {
            el.prims.clone()
        };
        for prim in &prims {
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
    (c, scene.width * k, page_h)
}

pub fn to_pdf_with(scene: &Scene, units_dpi: f32, opts: PdfOptions) -> Vec<u8> {
    to_pdf_set(std::slice::from_ref(scene), units_dpi, opts)
}

/// A multi-page PDF, one scene per page (a drawing set).
pub fn to_pdf_set(scenes: &[Scene], units_dpi: f32, opts: PdfOptions) -> Vec<u8> {
    let n = scenes.len();
    // Objects: 1 catalog, 2 pages, 3 font, then per page: page, contents.
    let mut objs = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{}] /Count {n} >>", (0..n).map(|i| format!("{} 0 R", 4 + 2 * i)).collect::<Vec<_>>().join(" ")),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_string(),
    ];
    for (i, scene) in scenes.iter().enumerate() {
        let (c, w, h) = page_content(scene, units_dpi, opts);
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.3} {h:.3}] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
            5 + 2 * i
        ));
        objs.push(format!("<< /Length {} >>\nstream\n{}endstream", c.len(), c));
    }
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
