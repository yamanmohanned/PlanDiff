//! Native PDF content extraction: path geometry and positioned text, in the
//! same pixel frame as `render_page` at the same DPI. Nothing in the content
//! stream is executed; operators are only interpreted for geometry.

use crate::{ImportError, ImportLimits};
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::kurbo::{Affine, BezPath, PathEl, Point as KPoint, Rect as KRect, Shape};
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache,
    InterpreterSettings, SoftMask,
};
use hayro::hayro_syntax::Pdf;
use plandiff_contracts::{Point, Rect};
use serde::{Deserialize, Serialize};

/// A straight piece of drawn geometry (curves are flattened), in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub a: Point,
    pub b: Point,
    /// Stroke width in pixels (0 for edges of filled shapes).
    pub width: f32,
    pub filled: bool,
}

/// One glyph with its Unicode text and bounding box, in pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextGlyph {
    pub text: String,
    pub origin: Point,
    pub bbox: Rect,
    /// Em size in pixels.
    pub size: f64,
    /// Baseline direction in radians.
    pub angle: f64,
    /// Glyphs of one show-text run share a run id (content order).
    pub run: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PageContent {
    pub width_px: u32,
    pub height_px: u32,
    pub segments: Vec<Segment>,
    pub glyphs: Vec<TextGlyph>,
    pub images: u32,
    /// Glyphs without a Unicode mapping (cannot be compared as text).
    pub unmapped_glyphs: u32,
    /// True when extraction stopped at the segment limit.
    pub truncated: bool,
}

const MAX_SEGMENTS: usize = 4_000_000;

struct Collector {
    out: PageContent,
    run: u32,
}

fn kp(p: KPoint) -> Point {
    Point::new(p.x, p.y)
}

impl Collector {
    fn push_path(&mut self, path: &BezPath, t: Affine, width: f32, filled: bool) {
        let path = t * path.clone();
        let mut start = KPoint::ZERO;
        let mut last = KPoint::ZERO;
        let mut push = |a: KPoint, b: KPoint, out: &mut PageContent| {
            if out.segments.len() >= MAX_SEGMENTS {
                out.truncated = true;
                return;
            }
            if (a - b).hypot() > 1e-6 {
                out.segments.push(Segment { a: kp(a), b: kp(b), width, filled });
            }
        };
        hayro::hayro_interpret::kurbo::flatten(path.iter(), 0.1, |el| match el {
            PathEl::MoveTo(p) => {
                start = p;
                last = p;
            }
            PathEl::LineTo(p) => {
                push(last, p, &mut self.out);
                last = p;
            }
            PathEl::ClosePath => {
                push(last, start, &mut self.out);
                last = start;
            }
            _ => {}
        });
    }
}

fn scale_of(t: &Affine) -> f64 {
    let [a, b, c, d, _, _] = t.as_coeffs();
    ((a * d - b * c).abs()).sqrt()
}

impl<'a> Device<'a> for Collector {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, mode: &DrawMode) {
        match mode {
            DrawMode::Stroke(s) => self.push_path(path, props.transform, (s.line_width as f64 * scale_of(&props.transform)) as f32, false),
            DrawMode::FillAndStroke(_, s) => {
                self.push_path(path, props.transform, (s.line_width as f64 * scale_of(&props.transform)) as f32, false)
            }
            DrawMode::Fill(_) => self.push_path(path, props.transform, 0.0, true),
            DrawMode::Invisible => {}
        }
    }
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        if matches!(mode, DrawMode::Invisible) {
            return;
        }
        self.run += 1;
        let glyphs = run.glyphs();
        for (i, g) in glyphs.iter().enumerate() {
            let t = props.transform * g.transform();
            let Some(text) = g.as_unicode().map(|u| match u {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            }) else {
                self.out.unmapped_glyphs += 1;
                continue;
            };
            // Glyph space: 1000 units per em; use the outline when available.
            let glyph_box = match &**g {
                Glyph::Outline(o) => {
                    let b = o.outline().bounding_box();
                    if b.area() > 0.0 { b } else { KRect::new(0.0, -200.0, 550.0, 750.0) }
                }
                _ => KRect::new(0.0, -200.0, 550.0, 750.0),
            };
            // Advance box: from this origin to the next glyph's origin when known.
            let adv = glyphs
                .get(i + 1)
                .map(|n| (g.transform().inverse() * n.transform()).translation().x)
                .filter(|v| *v > 0.0 && *v < 3000.0)
                .unwrap_or(glyph_box.x1.max(500.0));
            let em = KRect::new(glyph_box.x0.min(0.0), glyph_box.y0.min(-50.0), glyph_box.x1.max(adv), glyph_box.y1.max(650.0));
            let bb = t.transform_rect_bbox(em);
            let o = t * KPoint::ZERO;
            let x = t * KPoint::new(1000.0, 0.0);
            let size = scale_of(&t) * 1000.0;
            self.out.glyphs.push(TextGlyph {
                text,
                origin: kp(o),
                bbox: Rect::new(bb.x0, bb.y0, bb.x1, bb.y1),
                size,
                angle: (x.y - o.y).atan2(x.x - o.x),
                run: self.run,
            });
        }
    }
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {
        self.out.images += 1;
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Extract geometry and text of one page in pixels at `dpi`.
pub fn extract_page_content(bytes: &[u8], index: u32, dpi: f64, limits: &ImportLimits) -> Result<PageContent, ImportError> {
    crate::guarded(|| {
        let pdf = Pdf::new(bytes.to_vec()).map_err(|_| ImportError::Malformed("PDF could not be parsed".into()))?;
        let pages = pdf.pages();
        let count = pages.len() as u32;
        if pages.len() > limits.max_pages {
            return Err(ImportError::Malformed("page limit exceeded".into()));
        }
        let page = pages.get(index as usize).ok_or(ImportError::PageOutOfRange { requested: index, count })?;
        let scale = dpi / 72.0;
        let (w, h) = page.render_dimensions();
        let t = Affine::scale(scale) * page.initial_transform(true).to_kurbo();
        let cache = InterpreterCache::new();
        let bbox = KRect::new(0.0, 0.0, w as f64 * scale, h as f64 * scale);
        let mut ctx = Context::new(t, bbox, &cache, page.xref(), InterpreterSettings::default());
        let mut dev = Collector { out: PageContent::default(), run: 0 };
        interpret_page(page, &mut ctx, &mut dev);
        dev.out.width_px = (w as f64 * scale).ceil() as u32;
        dev.out.height_px = (h as f64 * scale).ceil() as u32;
        Ok(dev.out)
    })
}
