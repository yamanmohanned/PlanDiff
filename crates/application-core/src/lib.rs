//! Application core: runs the comparison pipeline for one sheet pair.
//!
//! Stages: import -> registration -> raster comparison -> result assembly.
//! Nothing is persisted or published until every stage has finished, so a
//! cancelled or failed comparison never leaves partial results behind.

pub mod report;

use plandiff_contracts::{
    now_ms, stable_id, ComparisonResult, ComparisonSettings, Point, Rect, RegistrationQuality, StageTimings, ENGINE_VERSION,
    SCHEMA_VERSION,
};
use plandiff_image::Gray;
use plandiff_import::{ImportError, ImportLimits, ImportedPage, PageContent};
use plandiff_raster_diff::{DiffLayers, PairIdentity};
use plandiff_registration::{prepare, register_prepared, RegistrationOptions};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

pub use plandiff_contracts as contracts;
pub use plandiff_import as import;
pub use plandiff_raster_diff as raster_diff;
pub use plandiff_registration as registration;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error(transparent)]
    Import(#[from] ImportError),
    #[error("the comparison was cancelled")]
    Cancelled,
}

/// Cooperative cancellation flag shared with the UI.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    fn check(&self) -> Result<(), CoreError> {
        if self.is_cancelled() { Err(CoreError::Cancelled) } else { Ok(()) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    ImportOriginal,
    ImportRevised,
    Registration,
    Comparison,
    Done,
}

/// A finished comparison: the authoritative result plus evidence rasters.
pub struct Comparison {
    pub result: ComparisonResult,
    pub revised: Gray,
    pub layers: DiffLayers,
}

/// Human-readable revision label derived from a file name.
pub fn revision_label(file_name: &str) -> String {
    Path::new(file_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| file_name.to_string())
}

pub fn compare_files(
    original: &Path,
    original_page: u32,
    revised: &Path,
    revised_page: u32,
    settings: &ComparisonSettings,
    cancel: &CancelToken,
    progress: &dyn Fn(Stage),
) -> Result<Comparison, CoreError> {
    let limits = ImportLimits::default();
    let t0 = Instant::now();
    progress(Stage::ImportOriginal);
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
    let bytes_a = plandiff_import::read_source(original, &limits)?;
    cancel.check()?;
    let bytes_b = plandiff_import::read_source(revised, &limits)?;
    let read_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut c = compare_bytes(
        SourceBytes { bytes: &bytes_a, file_name: &name(original), page: original_page },
        SourceBytes { bytes: &bytes_b, file_name: &name(revised), page: revised_page },
        settings,
        cancel,
        progress,
    )?;
    c.result.timings.import_ms += read_ms;
    c.result.timings.total_ms += read_ms;
    Ok(c)
}

/// One source document already in memory (read from disk, or embedded in a
/// project file), plus the page to compare.
#[derive(Clone, Copy)]
pub struct SourceBytes<'a> {
    pub bytes: &'a [u8],
    /// File name only; it becomes the revision label and `SourceRef.file_name`.
    pub file_name: &'a str,
    pub page: u32,
}

/// Compare two in-memory sources. Same pipeline and limits as [`compare_files`];
/// used to reopen projects from their embedded documents.
pub fn compare_bytes(
    original: SourceBytes<'_>,
    revised: SourceBytes<'_>,
    settings: &ComparisonSettings,
    cancel: &CancelToken,
    progress: &dyn Fn(Stage),
) -> Result<Comparison, CoreError> {
    let limits = ImportLimits::default();
    for s in [&original, &revised] {
        if s.bytes.len() as u64 > limits.max_file_bytes {
            return Err(ImportError::TooLarge { size: s.bytes.len() as u64, limit: limits.max_file_bytes }.into());
        }
    }
    let t0 = Instant::now();
    // Layer choices change what is rendered, never the documents' identity:
    // the sources keep the SHA-256 of the files as given.
    let mut layer_notes = layer_notes(original.bytes, revised.bytes, &settings.layers);
    let render_a = with_layers(original.bytes, &settings.layers, "original", &mut layer_notes);
    let render_b = with_layers(revised.bytes, &settings.layers, "revised", &mut layer_notes);
    progress(Stage::ImportOriginal);
    let mut a = plandiff_import::import_page_bytes(&render_a, original.file_name, original.page, settings.render_dpi, &limits)?;
    a.source.sha256 = contracts::sha256_hex(original.bytes);
    cancel.check()?;
    progress(Stage::ImportRevised);
    let mut b = plandiff_import::import_page_bytes(&render_b, revised.file_name, revised.page, settings.render_dpi, &limits)?;
    b.source.sha256 = contracts::sha256_hex(revised.bytes);
    cancel.check()?;
    // Native content is extracted only when both sides are PDFs.
    let native = if (settings.vector_compare || settings.text_compare)
        && a.source.format == contracts::SourceFormat::Pdf
        && b.source.format == contracts::SourceFormat::Pdf
    {
        let ca = plandiff_import::extract_page_content(&render_a, original.page, settings.render_dpi, &limits);
        let cb = plandiff_import::extract_page_content(&render_b, revised.page, settings.render_dpi, &limits);
        match (ca, cb) {
            (Ok(ca), Ok(cb)) => Native::Both(ca, cb),
            _ => Native::Failed,
        }
    } else {
        Native::NotPdf
    };
    cancel.check()?;
    let import_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut c = compare_pages_with_native(a, b, native, settings, cancel, progress)?;
    c.result.analysis.notes.extend(layer_notes);
    c.result.timings.import_ms = import_ms;
    c.result.timings.total_ms += import_ms;
    Ok(c)
}

/// Bytes to render with the layer choices; a file they cannot be applied to
/// (for example an encrypted PDF) is compared with its own default layers.
fn with_layers<'b>(bytes: &'b [u8], choices: &[contracts::LayerChoice], which: &str, notes: &mut Vec<String>) -> std::borrow::Cow<'b, [u8]> {
    match plandiff_import::apply_layer_choices(bytes, choices) {
        Ok(b) => b,
        Err(e) => {
            notes.push(format!("The layer choices could not be applied to the {which} document ({e}); its own default layers were compared."));
            std::borrow::Cow::Borrowed(bytes)
        }
    }
}

/// Plain-language notes on the layer choices of a comparison.
fn layer_notes(a: &[u8], b: &[u8], choices: &[contracts::LayerChoice]) -> Vec<String> {
    if choices.is_empty() {
        return Vec::new();
    }
    let names = |bytes: &[u8]| -> std::collections::HashSet<String> {
        plandiff_import::list_layers(bytes).unwrap_or_default().into_iter().map(|l| l.name).collect()
    };
    let (la, lb) = (names(a), names(b));
    let list = |visible: bool| choices.iter().filter(|c| c.visible == visible).map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ");
    let mut notes = Vec::new();
    let (hidden, shown) = (list(false), list(true));
    if !hidden.is_empty() {
        notes.push(format!("PDF layers turned off by the reviewer: {hidden}."));
    }
    if !shown.is_empty() {
        notes.push(format!("PDF layers turned on by the reviewer: {shown}."));
    }
    let missing: Vec<&str> = choices.iter().filter(|c| !la.contains(&c.name) || !lb.contains(&c.name)).map(|c| c.name.as_str()).collect();
    if !missing.is_empty() {
        notes.push(format!("Not in both revisions, so not applied to both: {}.", missing.join(", ")));
    }
    notes
}

/// Native PDF content available for a sheet pair.
pub enum Native {
    Both(PageContent, PageContent),
    NotPdf,
    Failed,
}

pub fn compare_pages(
    a: ImportedPage,
    b: ImportedPage,
    settings: &ComparisonSettings,
    cancel: &CancelToken,
    progress: &dyn Fn(Stage),
) -> Result<Comparison, CoreError> {
    compare_pages_with_native(a, b, Native::NotPdf, settings, cancel, progress)
}

pub fn compare_pages_with_native(
    a: ImportedPage,
    b: ImportedPage,
    native: Native,
    settings: &ComparisonSettings,
    cancel: &CancelToken,
    progress: &dyn Fn(Stage),
) -> Result<Comparison, CoreError> {
    let t0 = Instant::now();
    progress(Stage::Registration);
    let opts = RegistrationOptions { ink_contrast: settings.ink_contrast, ..Default::default() };
    let pa = prepare(&a.raster, settings.ink_contrast);
    cancel.check()?;
    let pb = prepare(&b.raster, settings.ink_contrast);
    cancel.check()?;
    let registration = register_prepared(&a.raster, &pa, &b.raster, &pb, &opts, settings.manual_transform);
    drop((pa, pb));
    let registration_ms = t0.elapsed().as_secs_f64() * 1000.0;
    cancel.check()?;

    progress(Stage::Comparison);
    let t1 = Instant::now();
    let sheet_id = format!("{}#p{}", revision_label(&b.source.file_name), b.source.page_index + 1);
    let identity = PairIdentity {
        original_revision: revision_label(&a.source.file_name),
        revised_revision: revision_label(&b.source.file_name),
        sheet_id,
        original_sha256: a.source.sha256.clone(),
        revised_sha256: b.source.sha256.clone(),
    };
    // An enlarged low-resolution image carries detail only down to its own
    // pixel; resampling and JPEG noise below that size are not changes.
    // Scale the raster tolerances by the larger enlargement of the two sheets
    // (the original is also enlarged by the alignment when its scale is > 1).
    let enlargement = b.enlargement.max(a.enlargement * registration.scale.max(1.0)).clamp(1.0, 4.0);
    // Below 1.3x (for example two PDFs printed on slightly different paper)
    // the sharp rendering keeps its detail; leave the settings as they are.
    let low_resolution = enlargement >= LOW_RESOLUTION_ENLARGEMENT;
    let raster_settings = if low_resolution {
        let mut s = settings.clone();
        // Measured on a real 72 DPI plan and on six degraded synthetic pairs
        // (see BENCHMARKS.md): significance grows with the enlargement and
        // region size with its square (both are in enlarged pixels); the
        // matching tolerance grows more gently, because widening "the same
        // line" also hides small text edits.
        s.tolerance_px *= enlargement.powf(0.75);
        s.significance_px *= enlargement;
        s.min_region_pixels = (s.min_region_pixels as f64 * enlargement * enlargement).round() as u32;
        s
    } else {
        settings.clone()
    };
    let mut diff = plandiff_raster_diff::compare_with(&a.raster, &b.raster, &registration, &raster_settings, &identity, low_resolution);
    let diff_ms = t1.elapsed().as_secs_f64() * 1000.0;
    cancel.check()?;

    let mut warnings = registration.warnings.clone();
    // Vector and text evidence, then fusion into one authoritative list.
    let t2 = Instant::now();
    let mut analysis = contracts::AnalysisSummary { raster: true, ..Default::default() };
    if low_resolution {
        analysis.notes.push(format!(
            "A low-resolution image was enlarged {enlargement:.1} times for the comparison; differences smaller than about {:.0} px are not reported.",
            raster_settings.significance_px
        ));
    }
    let (mut vector_records, mut text_diffs) = (None, None);
    match native {
        Native::NotPdf => analysis.notes.push("Vector and text comparison need both revisions as PDF.".into()),
        Native::Failed => analysis.notes.push("Native PDF content could not be read; compared the rendered pages only.".into()),
        Native::Both(ca, cb) => {
            analysis.original_segments = ca.segments.len() as u64;
            analysis.revised_segments = cb.segments.len() as u64;
            analysis.original_glyphs = ca.glyphs.len() as u64;
            analysis.revised_glyphs = cb.glyphs.len() as u64;
            if !settings.vector_compare {
                analysis.notes.push("Vector comparison is turned off.".into());
            } else if ca.segments.is_empty() || cb.segments.is_empty() {
                analysis.notes.push("At least one revision has no vector geometry (for example a scanned sheet); compared the rendered pages only.".into());
            } else if ca.truncated || cb.truncated {
                analysis.notes.push("Vector geometry exceeds the extraction limit; compared the rendered pages only.".into());
            } else {
                let vd = plandiff_vector_diff::compare(&ca.segments, &cb.segments, &registration.transform, &diff.layers.coverage, settings.vector_tolerance_px);
                let boundary = diff.layers.coverage.erode(3);
                let (sa, sr) = (&vd.sep_added, &vd.sep_removed);
                let sep_a = |i: usize| sa[i];
                let sep_r = |i: usize| sr[i];
                let rec = plandiff_raster_diff::build_records(&plandiff_raster_diff::RecordParams {
                    w: b.raster.w,
                    h: b.raster.h,
                    added: &vd.added,
                    removed: &vd.removed,
                    sep_added: &sep_a,
                    sep_removed: &sep_r,
                    boundary: &boundary,
                    group_distance_px: settings.group_distance_px,
                    min_region_pixels: 3,
                    significance_px: (1.6 * settings.vector_tolerance_px).max(1.0),
                    tolerance_px: settings.vector_tolerance_px,
                    size_scale: 12.0,
                    method: contracts::DetectionMethod::Vector,
                    registration: &registration,
                    identity: &identity,
                });
                if vd.stats.width_changed_samples >= 40 {
                    warnings.push(format!(
                        "Line weights differ along about {} px of unchanged geometry (presentation only, not reported as changes).",
                        vd.stats.width_changed_samples
                    ));
                }
                // Vector evidence also enters the evidence layers.
                diff.layers.added = diff.layers.added.or(&rec.added.dilate(1).and(&diff.layers.ink_revised.or(&rec.added)));
                diff.layers.removed = diff.layers.removed.or(&rec.removed.dilate(1).and(&diff.layers.ink_original.or(&rec.removed)));
                analysis.vector = true;
                vector_records = Some(rec.changes);
            }
            if !settings.text_compare {
                analysis.notes.push("Text comparison is turned off.".into());
            } else if ca.glyphs.is_empty() || cb.glyphs.is_empty() {
                if !(ca.glyphs.is_empty() && cb.glyphs.is_empty()) {
                    analysis.notes.push("Only one revision carries native text (text may have been converted to outlines); text was compared visually only.".into());
                }
            } else {
                let ta = plandiff_text_diff::tokenize(&ca.glyphs);
                let tb = plandiff_text_diff::tokenize(&cb.glyphs);
                let id_a = plandiff_sheets::sheet_number(&ta, ca.width_px as f64, ca.height_px as f64);
                let id_b = plandiff_sheets::sheet_number(&tb, cb.width_px as f64, cb.height_px as f64);
                if let (Some(x), Some(y)) = (&id_a, &id_b) {
                    if x != y {
                        warnings.push(format!(
                            "The sheet numbers differ ({x} in the original, {y} in the revised). Check that these are revisions of the same sheet; for drawing sets, use Match sheets."
                        ));
                    }
                }
                let cov = &diff.layers.coverage;
                let inside = |r: &contracts::Rect| {
                    let c = r.center();
                    c.x >= 0.0 && c.y >= 0.0 && (c.x as usize) < cov.w && (c.y as usize) < cov.h && cov.get(c.x as usize, c.y as usize)
                };
                let d: Vec<_> = plandiff_text_diff::diff(&ta, &tb, &registration.transform).into_iter().filter(|t| inside(&t.bounds)).collect();
                analysis.text = true;
                text_diffs = Some(d);
            }
        }
    }
    if analysis.vector || analysis.text {
        diff.changes = plandiff_fusion::fuse(plandiff_fusion::FusionInput {
            raster: std::mem::take(&mut diff.changes),
            vector: vector_records,
            text: text_diffs,
            registration: &registration,
            identity: &identity,
        });
    }
    let vector_text_ms = t2.elapsed().as_secs_f64() * 1000.0;
    cancel.check()?;

    let authoritative = registration.quality != RegistrationQuality::Unreliable;
    let changed: u64 = diff.layers.added.count() + diff.layers.removed.count();
    let ink: u64 = diff.layers.ink_revised.count().max(1);
    if changed as f64 > 0.3 * ink as f64 {
        warnings.push(format!(
            "{:.0}% of the drawing content differs. Check that these two files are revisions of the same sheet.",
            100.0 * changed as f64 / ink as f64
        ));
    }
    if diff.coverage.revised_ink_outside_coverage > 0 || diff.coverage.original_ink_outside_coverage > 0 {
        warnings.push(
            "Part of the drawing lies outside the area covered by both revisions and was not compared (it is not reported as added or removed).".into(),
        );
    }
    let comparison_id = stable_id(
        "cmp",
        &[&a.source.sha256, &a.source.page_index.to_string(), &b.source.sha256, &b.source.page_index.to_string(), &serde_json::to_string(settings).unwrap_or_default()],
    );
    progress(Stage::Done);
    let result = ComparisonResult {
        schema_version: SCHEMA_VERSION,
        engine_version: ENGINE_VERSION.to_string(),
        comparison_id,
        original: a.source,
        revised: b.source.clone(),
        settings: settings.clone(),
        registration,
        coverage: diff.coverage,
        changes: diff.changes,
        authoritative,
        warnings,
        timings: StageTimings { import_ms: 0.0, registration_ms, diff_ms, vector_text_ms, total_ms: registration_ms + diff_ms + vector_text_ms },
        created_at_ms: now_ms(),
        analysis,
    };
    Ok(Comparison { result, revised: b.raster, layers: diff.layers })
}

/// Encode a greyscale raster as PNG.
pub fn png_gray(g: &Gray) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = image::DynamicImage::ImageLuma8(g.to_luma()).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png);
    out
}

pub fn png_rgba(img: &image::RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    let _ = image::DynamicImage::ImageRgba8(img.clone()).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png);
    out
}

/// Build an in-memory page from a raster (tests, synthetic data, clipboard).
pub fn page_from_raster(raster: Gray, file_name: &str, dpi: Option<f64>) -> ImportedPage {
    let png = png_gray(&raster);
    ImportedPage {
        source: contracts::SourceRef {
            file_name: file_name.into(),
            sha256: contracts::sha256_hex(&png),
            format: contracts::SourceFormat::Png,
            page_index: 0,
            page_count: 1,
            width_px: raster.w as u32,
            height_px: raster.h as u32,
            dpi,
            content_kind: contracts::PageContentKind::Raster,
        },
        raster,
        enlargement: 1.0,
    }
}


/// From this enlargement on, a sheet is treated as a low-resolution image:
/// raster tolerances grow with the enlargement and faint ink counts as present.
pub const LOW_RESOLUTION_ENLARGEMENT: f64 = 1.3;

/// Most ignore areas and alignment points accepted for one comparison.
pub const MAX_IGNORE_REGIONS: usize = 200;
pub const MAX_CONTROL_POINTS: usize = 20;

/// Settings for comparing `previous`'s documents again.
///
/// `ignore_regions` (revised-sheet px) replaces the ignore areas; areas are
/// clamped to the sheet and slivers under 1 px dropped. `control_points` are
/// pairs (point on the aligned original as the viewer shows it, same point on
/// the revised sheet); they are mapped back to the original sheet through the
/// alignment that produced the view, and fitted as the manual alignment. An
/// empty list returns to automatic alignment. `None` keeps the current value.
pub fn rerun_settings(
    previous: &ComparisonResult,
    ignore_regions: Option<Vec<Rect>>,
    control_points: Option<Vec<(Point, Point)>>,
) -> Result<ComparisonSettings, String> {
    rerun_settings_with_layers(previous, ignore_regions, control_points, None)
}

/// Most layer choices accepted for one comparison.
pub const MAX_LAYER_CHOICES: usize = 500;

/// [`rerun_settings`] with PDF layer choices: `layers` replaces the choices
/// (names trimmed, empty names dropped, one choice per name, sorted so the
/// comparison id does not depend on click order). An empty list returns to
/// each file's default layers.
pub fn rerun_settings_with_layers(
    previous: &ComparisonResult,
    ignore_regions: Option<Vec<Rect>>,
    control_points: Option<Vec<(Point, Point)>>,
    layers: Option<Vec<contracts::LayerChoice>>,
) -> Result<ComparisonSettings, String> {
    let mut settings = previous.settings.clone();
    if let Some(choices) = layers {
        if choices.len() > MAX_LAYER_CHOICES {
            return Err(format!("at most {MAX_LAYER_CHOICES} layer choices are supported"));
        }
        let mut by_name = std::collections::BTreeMap::new();
        for c in choices {
            let name = c.name.trim().to_string();
            if !name.is_empty() && name.chars().count() <= 200 {
                by_name.insert(name, c.visible);
            }
        }
        settings.layers = by_name.into_iter().map(|(name, visible)| contracts::LayerChoice { name, visible }).collect();
    }
    let (w, h) = (previous.revised.width_px as f64, previous.revised.height_px as f64);
    if let Some(regions) = ignore_regions {
        if regions.len() > MAX_IGNORE_REGIONS {
            return Err(format!("at most {MAX_IGNORE_REGIONS} ignore areas are supported"));
        }
        settings.ignore_regions = regions
            .into_iter()
            .filter(|r| [r.x0, r.y0, r.x1, r.y1].iter().all(|v| v.is_finite()))
            .map(|r| Rect::new(r.x0.min(r.x1).clamp(0.0, w), r.y0.min(r.y1).clamp(0.0, h), r.x0.max(r.x1).clamp(0.0, w), r.y0.max(r.y1).clamp(0.0, h)))
            .filter(|r| r.width() >= 1.0 && r.height() >= 1.0)
            .collect();
    }
    if let Some(points) = control_points {
        if points.is_empty() {
            settings.manual_transform = None;
        } else {
            let finite = |p: &Point| p.x.is_finite() && p.y.is_finite();
            if points.len() > MAX_CONTROL_POINTS || !points.iter().all(|(p, q)| finite(p) && finite(q)) {
                return Err(format!("give 1 to {MAX_CONTROL_POINTS} point pairs"));
            }
            let inv = previous.registration.inverse_transform;
            let pairs: Vec<_> = points.iter().map(|(p, q)| (inv.apply(*p), *q)).collect();
            let t = registration::transform_from_control_points(&pairs).ok_or("the points do not define an alignment (two points of a pair may coincide)")?;
            if !t.is_finite() || !(0.2..=5.0).contains(&t.scale()) {
                return Err("the points give an implausible alignment (scale out of range); check that each pair marks the same spot".into());
            }
            settings.manual_transform = Some(t);
        }
    }
    Ok(settings)
}
#[cfg(test)]
mod tests;
