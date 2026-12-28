//! PDF review report (A4 landscape, standard Helvetica, no embedded fonts).

use crate::text::{decoded, width, win_ansi, wrap};
use crate::{format_utc, location, report_records, review_history, status_label, text_change, ReportContext, STATUSES};
use image::RgbaImage;
use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use plandiff_contracts::{ChangeCategory, ComparisonResult, RegistrationQuality, ENGINE_VERSION};
use std::collections::{BTreeMap, HashSet};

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
pub(crate) const CHANGE_COLS: [f32; 8] = [26.0, 92.0, 116.0, 94.0, 96.0, 112.0, 34.0, 200.0];
pub(crate) const TABLE_SIZE: f32 = 7.5;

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
}

struct Doc {
    pages: Vec<Page>,
    y: f32,
    replaced: usize,
}

const INK: [f32; 3] = [0.1, 0.1, 0.12];

impl Doc {
    fn new() -> Self {
        let mut d = Doc { pages: Vec::new(), y: TOP, replaced: 0 };
        d.new_page();
        d
    }
    fn page(&mut self) -> &mut Content {
        &mut self.pages.last_mut().expect("a page").content
    }
    fn new_page(&mut self) {
        self.pages.push(Page { content: Content::new(), image: false });
        self.y = TOP;
    }
    fn ensure(&mut self, h: f32) {
        if self.y - h < BOTTOM {
            self.new_page();
        }
    }
    fn enc(&mut self, s: &str) -> Vec<u8> {
        win_ansi(s, &mut self.replaced)
    }
    /// One show-text run at a baseline.
    fn show(&mut self, x: f32, y: f32, bytes: &[u8], size: f32, bold: bool, rgb: [f32; 3]) {
        let c = self.page();
        c.set_fill_rgb(rgb[0], rgb[1], rgb[2]);
        c.begin_text();
        c.set_font(if bold { BOLD } else { REGULAR }, size);
        c.next_line(x, y);
        c.show(Str(bytes));
        c.end_text();
    }
    /// One line of text; cut with "..." when it does not fit.
    fn line(&mut self, s: &str, size: f32, bold: bool) {
        let gap = size * 1.45;
        self.ensure(gap);
        self.y -= gap;
        let b = self.enc(s);
        if let Some(l) = wrap(&b, size, bold, W - 2.0 * M, 1).first() {
            self.show(M, self.y, l, size, bold, INK);
        }
    }
    fn paragraph(&mut self, s: &str, size: f32, rgb: [f32; 3]) {
        let b = self.enc(s);
        for l in wrap(&b, size, false, W - 2.0 * M, 20) {
            self.ensure(size * 1.4);
            self.y -= size * 1.4;
            self.show(M, self.y, &l, size, false, rgb);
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
    /// validator relies on it); cells wrap within their column.
    fn row(&mut self, cols: &[f32], cells: &[String], size: f32, bold: bool, max_lines: usize, shade: bool) {
        let encoded: Vec<Vec<u8>> = cells.iter().map(|s| self.enc(s)).collect();
        let wrapped: Vec<Vec<Vec<u8>>> =
            encoded.iter().zip(cols).map(|(b, w)| wrap(b, size, bold, w - 6.0, max_lines)).collect();
        let lines = wrapped.iter().map(|l| l.len().max(1)).max().unwrap_or(1);
        let lh = size * 1.3;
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
        for (cell, w) in wrapped.iter().zip(cols) {
            for (i, l) in cell.iter().enumerate() {
                self.show(x + 3.0, base - i as f32 * lh, l, size, bold, INK);
            }
            x += w;
        }
        self.y -= h;
    }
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
        r.original.file_name,
        r.original.page_index + 1,
        r.revised.file_name,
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
    let records = report_records(result, ctx);
    let history = review_history(result, ctx);
    let mut d = Doc::new();

    // Title block.
    d.line(TITLE, 18.0, true);
    d.y -= 4.0;
    let project = if ctx.project_name.trim().is_empty() { "Untitled project".to_string() } else { ctx.project_name.clone() };
    d.line(&format!("Project: {project}"), 10.0, false);
    d.line(&format!("Comparison: {}", comparison_label(result)), 10.0, false);
    d.line(&format!("Generated: {}", format_utc(ctx.generated_at_ms)), 10.0, false);
    d.line(&format!("Prepared by: {}", if ctx.author.trim().is_empty() { "not stated" } else { ctx.author.trim() }), 10.0, false);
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
    if let Some(img) = sheet {
        let (iw, ih) = img.dimensions();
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
        for (n, ch) in &records {
            let b = ch.bounds_revised;
            let (x0, y0) = (ox + b.x0 as f32 * s, oy + ph - b.y1 as f32 * s);
            let (bw, bh) = (((b.x1 - b.x0) as f32 * s).max(2.0), ((b.y1 - b.y0) as f32 * s).max(2.0));
            let label = n.to_string();
            let lw = width(label.as_bytes(), 6.5, true) + 4.0;
            let c = d.page();
            c.set_stroke_rgb(0.18, 0.44, 0.89);
            c.set_line_width(0.8);
            c.rect(x0 - 1.0, y0 - 1.0, bw + 2.0, bh + 2.0);
            c.stroke();
            c.set_fill_rgb(0.18, 0.44, 0.89);
            c.rect(x0 - 1.0, y0 + bh + 1.0, lw, 9.0);
            c.fill_nonzero();
            d.show(x0 + 1.0, y0 + bh + 3.0, label.as_bytes(), 6.5, true, [1.0, 1.0, 1.0]);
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
        notes.extend(c.comments.iter().map(|m| format!("{}: {}", m.author, m.text)));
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
    let cols = [110.0, 120.0, 26.0, 100.0, 414.0];
    d.row(&cols, &["When", "Reviewer", "#", "Change", "Action"].map(String::from), 8.0, true, 1, true);
    for (i, h) in history.iter().enumerate() {
        d.row(
            &cols,
            &[format_utc(h.at_ms), h.author.clone(), h.number.to_string(), h.change_id.clone(), h.action.describe()],
            7.5,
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
    if d.replaced > 0 {
        let msg = format!(
            "{} character(s) outside the Latin character set are shown as '?'. The Excel, CSV and JSON exports contain the exact text.",
            d.replaced
        );
        d.paragraph(&msg, 8.5, [0.6, 0.35, 0.0]);
    }

    // Header and footer on every page.
    let n_pages = d.pages.len();
    let mut ignored = 0usize;
    let header = win_ansi(&format!("{TITLE} - {project}"), &mut ignored);
    let header = wrap(&header, 7.5, false, W - 2.0 * M - 80.0, 1).into_iter().next().unwrap_or_default();
    for (i, p) in d.pages.iter_mut().enumerate() {
        let footer = format!("Page {} of {n_pages}", i + 1);
        let c = &mut p.content;
        c.set_fill_rgb(0.45, 0.47, 0.5);
        c.begin_text();
        c.set_font(REGULAR, 7.5);
        c.next_line(M, H - M + 4.0);
        c.show(Str(&header));
        c.end_text();
        c.begin_text();
        c.set_font(REGULAR, 7.5);
        c.next_line(W - M - width(footer.as_bytes(), 7.5, false), M - 14.0);
        c.show(Str(footer.as_bytes()));
        c.end_text();
    }

    // Assemble.
    let mut pdf = Pdf::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let f1 = Ref::new(3);
    let f2 = Ref::new(4);
    let img_ref = Ref::new(5);
    let info = Ref::new(6);
    let first = 7;
    let page_ids: Vec<Ref> = (0..n_pages).map(|i| Ref::new(first + 2 * i as i32)).collect();
    pdf.catalog(catalog).pages(tree);
    pdf.pages(tree).kids(page_ids.iter().copied()).count(n_pages as i32);
    pdf.type1_font(f1).base_font(Name(b"Helvetica")).encoding_predefined(Name(b"WinAnsiEncoding"));
    pdf.type1_font(f2).base_font(Name(b"Helvetica-Bold")).encoding_predefined(Name(b"WinAnsiEncoding"));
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
            res.fonts().pair(REGULAR, f1).pair(BOLD, f2);
            if p.image {
                res.x_objects().pair(IMAGE, img_ref);
            }
        }
        page.finish();
        pdf.stream(content_id, &p.content.finish());
    }
    pdf.finish()
}

/// Text runs of each page, in content order, with their baseline. Whitespace
/// is removed so wrapping and spacing cannot affect matching.
fn page_runs(bytes: &[u8]) -> Result<Vec<Vec<(String, f64)>>, String> {
    let limits = plandiff_import::ImportLimits::default();
    let info = plandiff_import::inspect_bytes(bytes, "report.pdf", &limits).map_err(|e| e.to_string())?;
    let mut pages = Vec::new();
    for p in &info.pages {
        let content = plandiff_import::extract_page_content(bytes, p.index, 72.0, &limits).map_err(|e| e.to_string())?;
        let mut runs: Vec<(u32, String, f64)> = Vec::new();
        for g in &content.glyphs {
            match runs.last_mut() {
                Some((r, s, _)) if *r == g.run => s.push_str(&g.text),
                _ => runs.push((g.run, g.text.clone(), g.origin.y)),
            }
        }
        pages.push(runs.into_iter().map(|(_, s, y)| (s.chars().filter(|c| !c.is_whitespace()).collect(), y)).collect());
    }
    Ok(pages)
}

/// What the report prints for `s` (after WinAnsi encoding), without whitespace.
fn norm(s: &str) -> String {
    let mut n = 0;
    decoded(&win_ansi(s, &mut n)).chars().filter(|c| !c.is_whitespace()).collect()
}

/// Read a PDF report back and check it against the authoritative records:
/// the summary and history counts match; every listed record appears in the
/// change table once, on a row that shows its number, category and review
/// status; it appears again once per history entry; nothing else is listed.
pub fn validate_pdf(result: &ComparisonResult, ctx: &ReportContext, bytes: &[u8]) -> Result<(), String> {
    let pages = page_runs(bytes)?;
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
                return Err(format!("the PDF row for change {} does not show \"{want}\"", c.id));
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
