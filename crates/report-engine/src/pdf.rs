//! PDF review report (A4 landscape, standard Helvetica, no embedded fonts).

use crate::shaping::{font, shape, width, wrap};
use crate::{format_utc, location, reviewer_settings, report_records, review_history, status_label, text_change, ReportContext, STATUSES};
use image::RgbaImage;
use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use subsetter::GlyphRemapper;
use plandiff_contracts::{ChangeCategory, ComparisonResult, RegistrationQuality, ENGINE_VERSION};
use std::collections::{BTreeMap, HashSet};
use rustybuzz::ttf_parser::GlyphId;

const W: f32 = 842.0;
const H: f32 = 595.0;
const M: f32 = 36.0;
const TOP: f32 = H - M - 18.0;
const BOTTOM: f32 = M + 18.0;
const REGULAR: Name<'static> = Name(b"F1");
const BOLD: Name<'static> = Name(b"F2");
const IMAGE: Name<'static> = Name(b"Im1");
/// Largest side of the embedded sheet image, in pixels.
const MAX_IMAGE_PX: u32 = 2400;

/// Change table columns (points). Category and status columns fit every label
/// on one line (checked by a test), so the validator reads them as one run.
pub(crate) const CHANGE_COLS: [f32; 8] = [22.0, 96.0, 118.0, 82.0, 94.0, 110.0, 32.0, 216.0];
pub(crate) const HISTORY_COLS: [f32; 5] = [100.0, 110.0, 22.0, 100.0, 438.0];
pub(crate) const TABLE_SIZE: f32 = 7.0;

pub const TITLE: &str = "PlanDiff comparison report";
pub const DISCLAIMER: &str = "Automated comparison supports professional review; it does not replace engineering verification. Machine detections are not approvals.";

const CATEGORIES: [ChangeCategory; 10] = [
    ChangeCategory::Added,
    ChangeCategory::Removed,
    ChangeCategory::Modified,
    ChangeCategory::MovedCandidate,
    ChangeCategory::DimensionAnnotationChanged,
    ChangeCategory::TextChanged,
    ChangeCategory::SpecificationChanged,
    ChangeCategory::PresentationOnly,
    ChangeCategory::Unclassified,
    ChangeCategory::RequiresReview,
];

struct Page {
    content: Content,
    image: bool,
    /// Text shown on this page in content order: (bold, subset glyph ids).
    shows: Vec<(bool, Vec<u16>)>,
}

/// Glyphs used from one embedded font, remapped to a dense subset.
#[derive(Default)]
struct FontUse {
    remap: GlyphRemapper,
    /// Subset glyph id -> the characters it stands for (first use wins).
    unicode: BTreeMap<u16, String>,
}

struct Doc {
    pages: Vec<Page>,
    y: f32,
    /// Characters the font cannot show.
    missing: usize,
    fonts: [FontUse; 2],
}

const INK: [f32; 3] = [0.1, 0.1, 0.12];

impl Doc {
    fn new() -> Self {
        let mut d = Doc { pages: Vec::new(), y: TOP, missing: 0, fonts: Default::default() };
        d.new_page();
        d
    }
    fn page(&mut self) -> &mut Content {
        &mut self.pages.last_mut().expect("a page").content
    }
    fn new_page(&mut self) {
        self.pages.push(Page { content: Content::new(), image: false, shows: Vec::new() });
        self.y = TOP;
    }
    fn ensure(&mut self, h: f32) {
        if self.y - h < BOTTOM {
            self.new_page();
        }
    }
    /// Shape `text` and show it with its left edge at `x` (or its right edge at
    /// `x + right_width` for right-to-left text when `right_width` is given).
    fn show_on(&mut self, page: usize, x: f32, y: f32, text: &str, size: f32, bold: bool, rgb: [f32; 3], right_width: Option<f32>) {
        let line = shape(text, bold);
        if line.glyphs.is_empty() {
            return;
        }
        self.missing += line.missing;
        let f = font(bold);
        let k = size / f.upem;
        let x = match right_width {
            Some(w) if line.rtl => x + w - line.width(size, bold),
            _ => x,
        };
        let fu = &mut self.fonts[bold as usize];
        // Map to subset ids and remember what each glyph stands for.
        let mut gids = Vec::with_capacity(line.glyphs.len());
        for g in &line.glyphs {
            let n = fu.remap.remap(g.gid);
            // `.notdef` (missing characters) gets no text: it prints as a box.
            if !g.text.is_empty() && g.gid != 0 {
                fu.unicode.entry(n).or_insert_with(|| g.text.clone());
            }
            gids.push(n);
        }
        // Segments of glyphs with the same vertical offset (Arabic marks can sit
        // above or below); within a segment, TJ adjustments carry the shaped
        // advances and horizontal offsets.
        let content = &mut self.pages[page].content;
        content.set_fill_rgb(rgb[0], rgb[1], rgb[2]);
        let mut pen = 0i32;
        let mut i = 0;
        let mut shown = Vec::new();
        while i < line.glyphs.len() {
            let yo = line.glyphs[i].y_offset;
            let mut j = i;
            while j < line.glyphs.len() && line.glyphs[j].y_offset == yo {
                j += 1;
            }
            content.begin_text();
            content.set_font(if bold { BOLD } else { REGULAR }, size);
            content.next_line(x + pen as f32 * k, y + yo as f32 * k);
            {
                let mut tj = content.show_positioned();
                let mut items = tj.items();
                // Pending move to the right before the next glyph, in thousandths
                // of an em (a TJ number moves left, hence the minus sign).
                let mut carry = 0f32;
                let em = 1000.0 / f.upem;
                for g in &line.glyphs[i..j] {
                    let n = gids[shown.len()];
                    let default = f.face.glyph_hor_advance(GlyphId(g.gid)).unwrap_or(0) as i32;
                    let pre = carry + g.x_offset as f32 * em;
                    if pre.abs() > 1e-3 {
                        items.adjust(-pre);
                    }
                    items.show(Str(&n.to_be_bytes()));
                    // The viewer advances by the font's default width; the shaped
                    // advance may differ, and this glyph's offset must be undone.
                    carry = (g.advance - default) as f32 * em - g.x_offset as f32 * em;
                    pen += g.advance;
                    shown.push(n);
                }
            }
            content.end_text();
            i = j;
        }
        self.pages[page].shows.push((bold, shown));
    }
    fn show(&mut self, x: f32, y: f32, text: &str, size: f32, bold: bool, rgb: [f32; 3]) {
        let p = self.pages.len() - 1;
        self.show_on(p, x, y, text, size, bold, rgb, None);
    }
    /// One line of text; cut with "..." when it does not fit.
    fn line(&mut self, s: &str, size: f32, bold: bool) {
        let gap = size * 1.45;
        self.ensure(gap);
        self.y -= gap;
        if let Some(l) = wrap(s, size, bold, W - 2.0 * M, 1).first() {
            let p = self.pages.len() - 1;
            self.show_on(p, M, self.y, l, size, bold, INK, Some(W - 2.0 * M));
        }
    }
    fn paragraph(&mut self, s: &str, size: f32, rgb: [f32; 3]) {
        for l in wrap(s, size, false, W - 2.0 * M, 20) {
            self.ensure(size * 1.4);
            self.y -= size * 1.4;
            let p = self.pages.len() - 1;
            self.show_on(p, M, self.y, &l, size, false, rgb, Some(W - 2.0 * M));
        }
    }
    fn heading(&mut self, s: &str) {
        self.ensure(48.0);
        self.y -= 10.0;
        self.line(s, 12.0, true);
        let y = self.y - 4.0;
        let c = self.page();
        c.set_stroke_rgb(0.75, 0.77, 0.8);
        c.set_line_width(0.5);
        c.move_to(M, y);
        c.line_to(W - M, y);
        c.stroke();
        self.y -= 6.0;
    }
    /// A table row. Every cell's first line shares one baseline (the
    /// validator relies on it); cells wrap within their column, and
    /// right-to-left text is right-aligned in its cell.
    fn row(&mut self, cols: &[f32], cells: &[String], size: f32, bold: bool, max_lines: usize, shade: bool) {
        let wrapped: Vec<Vec<String>> = cells.iter().zip(cols).map(|(c, w)| wrap(c, size, bold, w - 6.0, max_lines)).collect();
        let lines = wrapped.iter().map(|l| l.len().max(1)).max().unwrap_or(1);
        let lh = size * 1.35;
        let h = lines as f32 * lh + 4.0;
        if self.y - h < BOTTOM {
            self.new_page();
        }
        if shade {
            let y = self.y;
            let c = self.page();
            c.set_fill_rgb(0.94, 0.95, 0.97);
            c.rect(M, y - h, W - 2.0 * M, h);
            c.fill_nonzero();
        }
        let mut x = M;
        let base = self.y - size - 1.5;
        let p = self.pages.len() - 1;
        for (cell, w) in wrapped.iter().zip(cols) {
            for (i, l) in cell.iter().enumerate() {
                self.show_on(p, x + 3.0, base - i as f32 * lh, l, size, bold, INK, Some(w - 6.0));
            }
            x += w;
        }
        self.y -= h;
    }
}

/// Wrap text the user or a drawing supplied in a first-strong isolate, so its
/// own direction (Arabic or Latin) does not leak into the label around it.
fn iso(s: &str) -> String {
    format!("\u{2068}{s}\u{2069}")
}

fn quality_label(q: RegistrationQuality) -> &'static str {
    match q {
        RegistrationQuality::Reliable => "Reliable",
        RegistrationQuality::Questionable => "Questionable",
        RegistrationQuality::Unreliable => "Unreliable",
    }
}

fn comparison_label(r: &ComparisonResult) -> String {
    format!(
        "{} (page {}) -> {} (page {})",
        iso(&r.original.file_name),
        r.original.page_index + 1,
        iso(&r.revised.file_name),
        r.revised.page_index + 1
    )
}

/// Heading of the change table; the validator looks for it.
pub fn changes_heading(listed: usize, total: usize) -> String {
    if listed == total {
        format!("Changes ({listed})")
    } else {
        format!("Changes ({listed} of {total}; dismissed changes left out)")
    }
}

pub fn history_heading(n: usize) -> String {
    format!("Review history ({n} entries)")
}

fn summary_line(listed: usize, total: usize) -> String {
    format!("Changes listed: {listed} of {total}")
}

/// Build the PDF report. `sheet` is the overlay image of the revised sheet
/// (from the desktop evidence); without it the sheet page is left out.
pub fn to_pdf(result: &ComparisonResult, ctx: &ReportContext, sheet: Option<&RgbaImage>) -> Vec<u8> {
    build(result, ctx, sheet.map(Sheet::Image).unwrap_or(Sheet::None), true).0
}

/// The sheet page: the real image, or only its layout (for the validator,
/// which needs the text a report prints but not its pixels).
#[derive(Clone, Copy)]
pub(crate) enum Sheet<'a> {
    None,
    Image(&'a RgbaImage),
    Layout(u32, u32),
}

/// Lay out the report. Returns the PDF (when `write` is set) and the text each
/// page shows, in content order, as a text extractor should read it back.
pub(crate) fn build(result: &ComparisonResult, ctx: &ReportContext, sheet: Sheet<'_>, write: bool) -> (Vec<u8>, Vec<String>) {
    let records = report_records(result, ctx);
    let history = review_history(result, ctx);
    let mut d = Doc::new();

    // Title block.
    d.line(TITLE, 18.0, true);
    d.y -= 4.0;
    let project = if ctx.project_name.trim().is_empty() { "Untitled project".to_string() } else { ctx.project_name.clone() };
    d.line(&format!("Project: {}", iso(&project)), 10.0, false);
    d.line(&format!("Comparison: {}", comparison_label(result)), 10.0, false);
    d.line(&format!("Generated: {}", format_utc(ctx.generated_at_ms)), 10.0, false);
    d.line(&format!("Prepared by: {}", if ctx.author.trim().is_empty() { "not stated".into() } else { iso(ctx.author.trim()) }), 10.0, false);
    d.line(
        &format!(
            "Compared with engine {} (result schema {}); report written by engine {ENGINE_VERSION}.",
            result.engine_version, result.schema_version
        ),
        10.0,
        false,
    );
    if !result.authoritative {
        d.y -= 6.0;
        d.paragraph(
            "WARNING: the sheets could not be aligned reliably. This change list is not authoritative and must not be used to sign off the revision.",
            10.0,
            [0.75, 0.1, 0.1],
        );
    }

    d.heading("Documents");
    let cols = [70.0, 250.0, 40.0, 50.0, 90.0, 40.0, 230.0];
    d.row(&cols, &["Role", "File", "Page", "Format", "Raster (px)", "DPI", "SHA-256"].map(String::from), 8.0, true, 1, true);
    for (role, s) in [("Original", &result.original), ("Revised", &result.revised)] {
        d.row(
            &cols,
            &[
                role.to_string(),
                s.file_name.clone(),
                format!("{} of {}", s.page_index + 1, s.page_count),
                format!("{:?}", s.format).to_uppercase(),
                format!("{} x {}", s.width_px, s.height_px),
                s.dpi.map(|v| format!("{v:.0}")).unwrap_or_else(|| "-".into()),
                s.sha256.clone(),
            ],
            8.0,
            false,
            2,
            false,
        );
    }

    let reg = &result.registration;
    d.heading("Alignment");
    d.line(
        &format!(
            "{}: {:?} transform, scale {:.4}, rotation {:.3} deg, median / 90th percentile residual {:.2} / {:.2} px, inliers {:.1}%, overlap {:.1}%.",
            quality_label(reg.quality),
            reg.kind,
            reg.scale,
            reg.rotation_deg,
            reg.median_residual_px,
            reg.p90_residual_px,
            reg.inlier_ratio * 100.0,
            reg.overlap_coverage * 100.0
        ),
        9.0,
        false,
    );
    for line in reviewer_settings(result) {
        d.paragraph(&line, 9.0, [0.0, 0.0, 0.0]);
    }
    for w in reg.warnings.iter().chain(&result.warnings) {
        d.paragraph(&format!("Warning: {w}"), 9.0, [0.6, 0.35, 0.0]);
    }

    d.heading("Summary");
    let total = result.changes.len();
    d.line(&summary_line(records.len(), total), 10.0, true);
    let mut by_cat: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, c) in &records {
        *by_cat.entry(c.category.label()).or_default() += 1;
    }
    let cats: Vec<String> =
        CATEGORIES.iter().filter_map(|k| by_cat.get(k.label()).map(|n| format!("{}: {n}", k.label()))).collect();
    d.line(&format!("By category: {}", if cats.is_empty() { "none".into() } else { cats.join(", ") }), 9.0, false);
    let sts: Vec<String> = STATUSES
        .iter()
        .map(|s| (s, records.iter().filter(|(_, c)| c.review_status == *s).count()))
        .filter(|(_, n)| *n > 0)
        .map(|(s, n)| format!("{}: {n}", status_label(*s)))
        .collect();
    d.line(&format!("By review status: {}", if sts.is_empty() { "none".into() } else { sts.join(", ") }), 9.0, false);
    let a = &result.analysis;
    let analyses = [("rendered image", a.raster || !a.vector), ("vector geometry", a.vector), ("PDF text", a.text)]
        .iter()
        .filter(|(_, on)| *on)
        .map(|(n, _)| *n)
        .collect::<Vec<_>>()
        .join(", ");
    d.line(&format!("Analyses: {analyses}"), 9.0, false);

    // Sheet image with numbered markers.
    let mut image_data = None;
    let dims = match sheet {
        Sheet::None => None,
        Sheet::Image(img) => Some(img.dimensions()),
        Sheet::Layout(w, h) => Some((w, h)),
    };
    if let Some((iw, ih)) = dims {
        if let (Sheet::Image(img), true) = (sheet, write) {
            let k = (MAX_IMAGE_PX as f32 / iw.max(ih) as f32).min(1.0);
            let small = if k < 1.0 {
                image::imageops::resize(
                    img,
                    ((iw as f32 * k).round() as u32).max(1),
                    ((ih as f32 * k).round() as u32).max(1),
                    image::imageops::FilterType::Triangle,
                )
            } else {
                img.clone()
            };
            let rgb: Vec<u8> = small.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
            image_data = Some((compress_to_vec_zlib(&rgb, 6), small.width(), small.height()));
        }
        d.new_page();
        d.line(&format!("Sheet: {} (revised; changes numbered as in the table)", result.revised.file_name), 11.0, true);
        let area_top = d.y - 8.0;
        let (aw, ah) = (W - 2.0 * M, area_top - BOTTOM);
        let s = (aw / iw as f32).min(ah / ih as f32);
        let (pw, ph) = (iw as f32 * s, ih as f32 * s);
        let (ox, oy) = (M + (aw - pw) / 2.0, area_top - ph);
        {
            let pg = d.pages.last_mut().expect("page");
            pg.image = true;
            let c = &mut pg.content;
            c.save_state();
            c.transform([pw, 0.0, 0.0, ph, ox, oy]);
            c.x_object(IMAGE);
            c.restore_state();
            c.set_stroke_rgb(0.6, 0.62, 0.66);
            c.set_line_width(0.5);
            c.rect(ox, oy, pw, ph);
            c.stroke();
        }
        for r in &result.settings.ignore_regions {
            let (x0, y0) = (ox + r.x0 as f32 * s, oy + ph - r.y1 as f32 * s);
            let (bw, bh) = (((r.x1 - r.x0) as f32 * s).max(1.0), ((r.y1 - r.y0) as f32 * s).max(1.0));
            let c = d.page();
            // Diagonal hatching inside the area.
            c.save_state();
            c.rect(x0, y0, bw, bh);
            c.clip_nonzero();
            c.end_path();
            c.set_stroke_gray(0.55);
            c.set_line_width(0.4);
            let mut t = -bh;
            while t < bw {
                c.move_to(x0 + t, y0);
                c.line_to(x0 + t + bh, y0 + bh);
                t += 4.0;
            }
            c.stroke();
            c.restore_state();
            c.set_stroke_gray(0.4);
            c.set_line_width(0.6);
            c.set_dash_pattern([3.0, 2.0], 0.0);
            c.rect(x0, y0, bw, bh);
            c.stroke();
            c.set_dash_pattern([], 0.0);
        }
        for (n, ch) in &records {
            let b = ch.bounds_revised;
            let (x0, y0) = (ox + b.x0 as f32 * s, oy + ph - b.y1 as f32 * s);
            let (bw, bh) = (((b.x1 - b.x0) as f32 * s).max(2.0), ((b.y1 - b.y0) as f32 * s).max(2.0));
            let label = n.to_string();
            let lw = width(&label, 6.5, true) + 4.0;
            let c = d.page();
            c.set_stroke_rgb(0.18, 0.44, 0.89);
            c.set_line_width(0.8);
            c.rect(x0 - 1.0, y0 - 1.0, bw + 2.0, bh + 2.0);
            c.stroke();
            c.set_fill_rgb(0.18, 0.44, 0.89);
            c.rect(x0 - 1.0, y0 + bh + 1.0, lw, 9.0);
            c.fill_nonzero();
            d.show(x0 + 1.0, y0 + bh + 3.0, &label, 6.5, true, [1.0, 1.0, 1.0]);
        }
        d.new_page();
    }

    // Change table.
    d.heading(&changes_heading(records.len(), total));
    let cols = CHANGE_COLS;
    d.row(
        &cols,
        &["#", "ID", "Category", "Status", "Location (px)", "Before -> After", "Conf.", "Notes and comments"].map(String::from),
        8.0,
        true,
        1,
        true,
    );
    for (i, (n, c)) in records.iter().enumerate() {
        let mut notes: Vec<String> = c.uncertainty_notes.clone();
        notes.extend(c.comments.iter().map(|m| format!("{}: {}", iso(&m.author), iso(&m.text))));
        d.row(
            &cols,
            &[
                n.to_string(),
                c.id.clone(),
                c.category.label().to_string(),
                status_label(c.review_status).to_string(),
                location(c),
                text_change(c),
                format!("{:.0}%", c.confidence * 100.0),
                notes.join(" | "),
            ],
            TABLE_SIZE,
            false,
            5,
            i % 2 == 1,
        );
    }
    if records.is_empty() {
        d.line("No changes to list.", 9.0, false);
    }

    // Review history.
    d.heading(&history_heading(history.len()));
    let cols = HISTORY_COLS;
    d.row(&cols, &["When", "Reviewer", "#", "Change", "Action"].map(String::from), 8.0, true, 1, true);
    for (i, h) in history.iter().enumerate() {
        d.row(
            &cols,
            &[
                format_utc(h.at_ms),
                h.author.clone(),
                h.number.to_string(),
                h.change_id.clone(),
                match &h.action {
                    crate::HistoryAction::Comment(t) => format!("Comment: {}", iso(t)),
                    other => other.describe(),
                },
            ],
            TABLE_SIZE,
            false,
            4,
            i % 2 == 1,
        );
    }
    if history.is_empty() {
        d.line("No review decisions or comments yet.", 9.0, false);
    }
    d.y -= 8.0;
    d.paragraph(DISCLAIMER, 8.5, [0.35, 0.37, 0.4]);
    if d.missing > 0 {
        let msg = format!(
            "{} character(s) are not in the report font (DejaVu Sans) and print as empty boxes. The Excel, CSV and JSON exports contain the exact text.",
            d.missing
        );
        d.paragraph(&msg, 8.5, [0.6, 0.35, 0.0]);
    }

    // Header and footer on every page.
    let n_pages = d.pages.len();
    let header = format!("{TITLE} - {}", iso(&project));
    let header = wrap(&header, 7.5, false, W - 2.0 * M - 80.0, 1).into_iter().next().unwrap_or_default();
    for i in 0..n_pages {
        let footer = format!("Page {} of {n_pages}", i + 1);
        let grey = [0.45, 0.47, 0.5];
        d.show_on(i, M, H - M + 4.0, &header, 7.5, false, grey, Some(W - 2.0 * M - 80.0));
        d.show_on(i, W - M - width(&footer, 7.5, false), M - 14.0, &footer, 7.5, false, grey, None);
    }

    // What each page reads back as.
    let texts: Vec<String> = d
        .pages
        .iter()
        .map(|p| {
            p.shows
                .iter()
                .flat_map(|(bold, gids)| gids.iter().map(move |g| (*bold, *g)))
                .filter_map(|(bold, g)| d.fonts[bold as usize].unicode.get(&g).map(String::as_str))
                .collect::<String>()
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect()
        })
        .collect();
    if !write {
        return (Vec::new(), texts);
    }

    // Assemble.
    let mut pdf = Pdf::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let font_refs = [Ref::new(3), Ref::new(4)];
    let img_ref = Ref::new(5);
    let info = Ref::new(6);
    let first = 7;
    let page_ids: Vec<Ref> = (0..n_pages).map(|i| Ref::new(first + 2 * i as i32)).collect();
    let mut next = first + 2 * n_pages as i32;
    let mut alloc = || {
        let r = Ref::new(next);
        next += 1;
        r
    };
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree).kids(page_ids.iter().copied()).count(n_pages as i32);
    for (bold, fu) in d.fonts.iter().enumerate() {
        let bold = bold == 1;
        let f = font(bold);
        let (cid_ref, desc_ref, file_ref, cmap_ref) = (alloc(), alloc(), alloc(), alloc());
        // Subset tag: six letters derived from the glyph set, as PDF requires.
        let tag: String = {
            let mut h: u32 = 2166136261;
            for g in fu.remap.remapped_gids() {
                h = (h ^ g as u32).wrapping_mul(16777619);
            }
            (0..6).map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char).collect()
        };
        let base = format!("{tag}+{}", f.postscript_name);
        let system = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
        pdf.type0_font(font_refs[bold as usize])
            .base_font(Name(base.as_bytes()))
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(cid_ref)
            .to_unicode(cmap_ref);
        let scale = 1000.0 / f.upem;
        let widths: Vec<f32> = fu
            .remap
            .remapped_gids()
            .map(|old| f.face.glyph_hor_advance(GlyphId(old)).unwrap_or(0) as f32 * scale)
            .collect();
        {
            let mut cid = pdf.cid_font(cid_ref);
            cid.subtype(CidFontType::Type2);
            cid.base_font(Name(base.as_bytes()));
            cid.system_info(system);
            cid.font_descriptor(desc_ref);
            cid.default_width(0.0);
            cid.cid_to_gid_map_predefined(Name(b"Identity"));
            cid.widths().consecutive(0, widths.iter().copied());
        }
        let bb = f.face.global_bounding_box();
        pdf.font_descriptor(desc_ref)
            .name(Name(base.as_bytes()))
            .flags(FontFlags::NON_SYMBOLIC)
            .bbox(Rect::new(bb.x_min as f32 * scale, bb.y_min as f32 * scale, bb.x_max as f32 * scale, bb.y_max as f32 * scale))
            .italic_angle(0.0)
            .ascent(f.face.ascender() as f32 * scale)
            .descent(f.face.descender() as f32 * scale)
            .cap_height(f.face.capital_height().unwrap_or(f.face.ascender()) as f32 * scale)
            .stem_v(if bold { 140.0 } else { 80.0 })
            .font_file2(file_ref);
        let program = subsetter::subset(f.data, 0, &fu.remap).unwrap_or_else(|_| f.data.to_vec());
        let packed = compress_to_vec_zlib(&program, 6);
        pdf.stream(file_ref, &packed).filter(Filter::FlateDecode).pair(Name(b"Length1"), program.len() as i32);
        let mut cmap = UnicodeCmap::new(Name(b"Custom"), system);
        for (gid, text) in &fu.unicode {
            cmap.pair_with_multiple(*gid, text.chars());
        }
        pdf.cmap(cmap_ref, &cmap.finish());
    }
    if let Some((data, w, h)) = &image_data {
        let mut im = pdf.image_xobject(img_ref, data);
        im.filter(Filter::FlateDecode);
        im.width(*w as i32);
        im.height(*h as i32);
        im.color_space().device_rgb();
        im.bits_per_component(8);
        im.finish();
    }
    {
        let title = format!("{TITLE}: {}", comparison_label(result));
        let producer = format!("PlanDiff {ENGINE_VERSION}");
        let mut di = pdf.document_info(info);
        di.title(TextStr(&title));
        di.producer(TextStr(&producer));
        if !ctx.author.trim().is_empty() {
            di.author(TextStr(ctx.author.trim()));
        }
    }
    for (i, p) in d.pages.into_iter().enumerate() {
        let content_id = Ref::new(first + 2 * i as i32 + 1);
        let mut page = pdf.page(page_ids[i]);
        page.media_box(Rect::new(0.0, 0.0, W, H));
        page.parent(tree);
        page.contents(content_id);
        {
            let mut res = page.resources();
            res.fonts().pair(REGULAR, font_refs[0]).pair(BOLD, font_refs[1]);
            if p.image {
                res.x_objects().pair(IMAGE, img_ref);
            }
        }
        page.finish();
        pdf.stream(content_id, &p.content.finish());
    }
    (pdf.finish(), texts)
}

/// Text of each page as extracted from the PDF (glyph by glyph, in content
/// order, whitespace removed), plus the runs with their baselines.
type PageText = (String, Vec<(String, f64)>);

pub(crate) fn read_pages(bytes: &[u8]) -> Result<Vec<PageText>, String> {
    let limits = plandiff_import::ImportLimits::default();
    let info = plandiff_import::inspect_bytes(bytes, "report.pdf", &limits).map_err(|e| e.to_string())?;
    let mut pages = Vec::new();
    for p in &info.pages {
        let content = plandiff_import::extract_page_content(bytes, p.index, 72.0, &limits).map_err(|e| e.to_string())?;
        let all: String = content.glyphs.iter().flat_map(|g| g.text.chars()).filter(|c| !c.is_whitespace()).collect();
        // One text show (one cell line, or a segment of it) is one run.
        let mut runs: Vec<(u32, String, f64)> = Vec::new();
        for g in &content.glyphs {
            match runs.last_mut() {
                Some((r, s, _)) if *r == g.run => s.push_str(&g.text),
                _ => runs.push((g.run, g.text.clone(), g.origin.y)),
            }
        }
        pages.push((all, runs.into_iter().map(|(_, s, y)| (s.chars().filter(|c| !c.is_whitespace()).collect(), y)).collect()));
    }
    Ok(pages)
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Read a PDF report back and check it against the authoritative records:
/// every page shows exactly the text the records produce (character for
/// character, Arabic included); the summary and history counts match; every
/// listed record appears in the change table once, on a row that shows its
/// number, category and review status; it appears again once per history
/// entry; nothing else is listed.
pub fn validate_pdf(result: &ComparisonResult, ctx: &ReportContext, bytes: &[u8]) -> Result<(), String> {
    let read = read_pages(bytes)?;
    let expected_plain = build(result, ctx, Sheet::None, false).1;
    let expected = if expected_plain.len() == read.len() {
        expected_plain
    } else {
        build(result, ctx, Sheet::Layout(result.revised.width_px, result.revised.height_px), false).1
    };
    if expected.len() != read.len() {
        return Err(format!("the PDF report has {} pages; the records give {}", read.len(), expected.len()));
    }
    for (i, ((got, _), want)) in read.iter().zip(&expected).enumerate() {
        if got != want {
            let at = got.chars().zip(want.chars()).take_while(|(a, b)| a == b).count();
            let near: String = want.chars().skip(at.saturating_sub(10)).take(30).collect();
            return Err(format!("page {} of the PDF report does not read back as the records (first difference near \"{near}\")", i + 1));
        }
    }
    let pages: Vec<Vec<(String, f64)>> = read.into_iter().map(|(_, runs)| runs).collect();
    let records = report_records(result, ctx);
    let history = review_history(result, ctx);
    let total = result.changes.len();
    let all: Vec<&String> = pages.iter().flatten().map(|(t, _)| t).collect();
    for needed in [summary_line(records.len(), total), changes_heading(records.len(), total), history_heading(history.len())] {
        let n = norm(&needed);
        if !all.iter().any(|t| **t == n) {
            return Err(format!("the PDF report is missing \"{needed}\""));
        }
    }
    let known: HashSet<String> = result.changes.iter().map(|c| norm(&c.id)).collect();
    let ids: Vec<(usize, &String, f64)> = pages
        .iter()
        .enumerate()
        .flat_map(|(pi, runs)| runs.iter().filter(|(t, _)| known.contains(t)).map(move |(t, y)| (pi, t, *y)))
        .collect();
    for (n, c) in &records {
        let id = norm(&c.id);
        // The change table comes before the history, so the first occurrence is its row.
        let Some(&(pi, _, y)) = ids.iter().find(|(_, t, _)| **t == id) else {
            return Err(format!("change {} is missing from the PDF report", c.id));
        };
        let row: Vec<&String> = pages[pi].iter().filter(|(_, ry)| (ry - y).abs() < 0.5).map(|(t, _)| t).collect();
        for want in [n.to_string(), c.category.label().to_string(), status_label(c.review_status).to_string()] {
            if !row.iter().any(|t| **t == norm(&want)) {
                return Err(format!("the PDF row for change {} does not show \"{want}\" (row reads {row:?})", c.id));
            }
        }
        let expected = 1 + history.iter().filter(|h| h.change_id == c.id).count();
        let found = ids.iter().filter(|(_, t, _)| **t == id).count();
        if found != expected {
            return Err(format!("change {} appears {found} times in the PDF report; expected {expected}", c.id));
        }
    }
    let listed: HashSet<String> = records.iter().map(|(_, c)| norm(&c.id)).collect();
    if let Some((_, t, _)) = ids.iter().find(|(_, t, _)| !listed.contains(*t)) {
        return Err(format!("the PDF report lists change {t}, which should have been left out"));
    }
    Ok(())
}
