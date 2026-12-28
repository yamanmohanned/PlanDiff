//! Application core: runs the comparison pipeline for one sheet pair.
//!
//! Stages: import -> registration -> raster comparison -> result assembly.
//! Nothing is persisted or published until every stage has finished, so a
//! cancelled or failed comparison never leaves partial results behind.

pub mod report;

use plandiff_contracts::{
    now_ms, stable_id, ComparisonResult, ComparisonSettings, RegistrationQuality, StageTimings, ENGINE_VERSION,
    SCHEMA_VERSION,
};
use plandiff_image::Gray;
use plandiff_import::{ImportError, ImportLimits, ImportedPage};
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
    let a = plandiff_import::import_page(original, original_page, settings.render_dpi, &limits)?;
    cancel.check()?;
    progress(Stage::ImportRevised);
    let b = plandiff_import::import_page(revised, revised_page, settings.render_dpi, &limits)?;
    cancel.check()?;
    let import_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let mut c = compare_pages(a, b, settings, cancel, progress)?;
    c.result.timings.import_ms = import_ms;
    c.result.timings.total_ms += import_ms;
    Ok(c)
}

pub fn compare_pages(
    a: ImportedPage,
    b: ImportedPage,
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
    let diff = plandiff_raster_diff::compare(&a.raster, &b.raster, &registration, settings, &identity);
    let diff_ms = t1.elapsed().as_secs_f64() * 1000.0;
    cancel.check()?;

    let mut warnings = registration.warnings.clone();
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
        timings: StageTimings { import_ms: 0.0, registration_ms, diff_ms, total_ms: registration_ms + diff_ms },
        created_at_ms: now_ms(),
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
    }
}

#[cfg(test)]
mod tests;
