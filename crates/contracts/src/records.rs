use crate::{Point, Rect, SimilarityTransform};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Immutable identity of one source page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceRef {
    /// File name only (never a full path, to keep reports free of local paths).
    pub file_name: String,
    /// SHA-256 of the original file bytes.
    pub sha256: String,
    /// Detected container format.
    pub format: SourceFormat,
    /// Zero-based page index inside the source.
    pub page_index: u32,
    pub page_count: u32,
    /// Size of the raster used for comparison.
    pub width_px: u32,
    pub height_px: u32,
    /// Resolution of the comparison raster, when known.
    pub dpi: Option<f64>,
    /// How the page content was classified during import.
    pub content_kind: PageContentKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceFormat {
    Pdf,
    Png,
    Jpeg,
    Tiff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageContentKind {
    /// Native vector paths and/or text, no raster images.
    Vector,
    /// A raster image only (scan or exported image).
    Raster,
    /// Both vector content and embedded raster images.
    Mixed,
    /// Page contains nothing drawable that we recognised.
    Empty,
}

/// Comparison settings. All pixel quantities are at the comparison raster resolution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonSettings {
    /// Resolution used when rasterizing vector sources (PDF).
    pub render_dpi: f64,
    /// Ink farther than this from any ink on the other revision is a candidate change.
    pub tolerance_px: f64,
    /// A candidate region is reported only if some of its pixels are at least
    /// this far from ink on the other revision. Regions below it are thin
    /// slivers produced by line weight, anti-aliasing or resampling.
    pub significance_px: f64,
    /// Candidate change pixels are grouped when closer than this distance.
    pub group_distance_px: f64,
    /// Regions smaller than this (in changed pixels) are discarded as noise.
    pub min_region_pixels: u32,
    /// Darkness below local background (0-255) that counts as ink.
    pub ink_contrast: u8,
    /// Remove isolated speckles before grouping (scan noise).
    pub denoise: bool,
    /// Regions, in revised-sheet pixels, that are excluded from comparison.
    pub ignore_regions: Vec<Rect>,
    /// Use only the supplied manual transform instead of automatic registration.
    pub manual_transform: Option<SimilarityTransform>,
    /// Compare native vector geometry when both sources are vector PDFs.
    #[serde(default = "yes")]
    pub vector_compare: bool,
    /// Centreline distance (px) under which vector geometry counts as unchanged.
    #[serde(default = "default_vector_tolerance")]
    pub vector_tolerance_px: f64,
    /// Compare native PDF text when both sources carry it.
    #[serde(default = "yes")]
    pub text_compare: bool,
    /// PDF layers turned on or off by the reviewer, matched by name in both
    /// revisions. Empty: each file's own default layers. Left out of the
    /// stored settings when empty, so earlier comparison ids are unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<LayerChoice>,
}

/// A reviewer's choice for one PDF layer (optional content group).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LayerChoice {
    pub name: String,
    pub visible: bool,
}

fn yes() -> bool {
    true
}
fn default_vector_tolerance() -> f64 {
    0.6
}

impl Default for ComparisonSettings {
    fn default() -> Self {
        Self {
            render_dpi: 150.0,
            tolerance_px: 1.5,
            significance_px: 2.6,
            group_distance_px: 14.0,
            min_region_pixels: 16,
            ink_contrast: 60,
            denoise: true,
            ignore_regions: Vec::new(),
            manual_transform: None,
            vector_compare: true,
            vector_tolerance_px: 0.6,
            text_compare: true,
            layers: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransformKind {
    Identity,
    Translation,
    Similarity,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrationQuality {
    Reliable,
    Questionable,
    Unreliable,
}

/// Result of aligning the original revision onto the revised revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistrationReport {
    /// Maps original-raster pixels to revised-raster pixels.
    pub transform: SimilarityTransform,
    /// Maps revised-raster pixels back to original-raster pixels.
    pub inverse_transform: SimilarityTransform,
    pub kind: TransformKind,
    pub method: String,
    pub scale: f64,
    pub rotation_deg: f64,
    /// Fraction of sampled original ink points that land within the inlier
    /// distance of revised ink after alignment.
    pub inlier_ratio: f64,
    /// Median / 90th percentile distance (px) of inlier correspondences.
    pub median_residual_px: f64,
    pub p90_residual_px: f64,
    /// Fraction of the revised sheet covered by the aligned original sheet.
    pub overlap_coverage: f64,
    pub quality: RegistrationQuality,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeCategory {
    Added,
    Removed,
    Modified,
    MovedCandidate,
    DimensionAnnotationChanged,
    TextChanged,
    SpecificationChanged,
    PresentationOnly,
    Unclassified,
    RequiresReview,
}

impl ChangeCategory {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Added => "Added",
            Self::Removed => "Removed",
            Self::Modified => "Modified",
            Self::MovedCandidate => "Moved (candidate)",
            Self::DimensionAnnotationChanged => "Dimension annotation changed",
            Self::TextChanged => "Text changed",
            Self::SpecificationChanged => "Specification changed",
            Self::PresentationOnly => "Presentation only",
            Self::Unclassified => "Unclassified",
            Self::RequiresReview => "Requires review",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectionMethod {
    Raster,
    Vector,
    Text,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    Pending,
    Confirmed,
    Dismissed,
    RequiresClarification,
    Resolved,
}

/// Who produced a record. Machine detections are never professional approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordOrigin {
    Machine,
    Human,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewComment {
    pub author: String,
    pub text: String,
    pub created_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReviewEvent {
    pub author: String,
    pub from: ReviewStatus,
    pub to: ReviewStatus,
    pub at_ms: u64,
}

/// Raw measurements backing a change. Nothing here is interpolated or invented.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct ChangeMeasurements {
    /// Ink pixels present only in the revised revision.
    pub added_pixels: u32,
    /// Ink pixels present only in the (aligned) original revision.
    pub removed_pixels: u32,
    /// Mean distance (px) from changed ink to the nearest ink on the other revision.
    pub mean_separation_px: f64,
    /// For moved candidates: displacement of the matched content (revised px).
    pub displacement_px: Option<Point>,
}

/// One reviewable change. This is the single authoritative record shown in the
/// workspace and written to every report format.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeRecord {
    /// Stable identifier derived from the compared sources and the change location.
    pub id: String,
    pub original_revision: String,
    pub revised_revision: String,
    pub sheet_id: String,
    /// Bounds in revised-sheet pixels.
    pub bounds_revised: Rect,
    /// Bounds in original-sheet pixels (inverse registration transform).
    pub bounds_original: Rect,
    pub category: ChangeCategory,
    pub method: DetectionMethod,
    /// Heuristic confidence in [0, 1]. Not a professional approval.
    pub confidence: f64,
    /// Why the record may be uncertain (empty when nothing notable).
    pub uncertainty_notes: Vec<String>,
    pub origin: RecordOrigin,
    pub review_status: ReviewStatus,
    pub review_history: Vec<ReviewEvent>,
    pub comments: Vec<ReviewComment>,
    pub measurements: ChangeMeasurements,
    /// Identifiers of records this one is linked with (e.g. both ends of a move).
    pub related_ids: Vec<String>,
    /// Every analysis that found evidence for this change (`method` is the primary one).
    #[serde(default)]
    pub evidence_methods: Vec<DetectionMethod>,
    /// Text before and after, exactly as extracted, for text and dimension changes.
    #[serde(default)]
    pub text: Option<TextChange>,
    pub created_at_ms: u64,
    pub modified_at_ms: u64,
}

/// Exact text evidence. Strings are kept verbatim (decimal points, signs,
/// units and symbols are never normalised away); only runs of whitespace are
/// collapsed for comparison.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextChange {
    pub before: Option<String>,
    pub after: Option<String>,
    /// Both sides parse as a numeric annotation (dimension, level, value).
    pub numeric: bool,
}

/// Which analyses ran for a sheet pair and what they saw.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct AnalysisSummary {
    pub raster: bool,
    pub vector: bool,
    pub text: bool,
    pub original_segments: u64,
    pub revised_segments: u64,
    pub original_glyphs: u64,
    pub revised_glyphs: u64,
    /// Why vector or text comparison did not run, when it did not.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct CoverageStats {
    /// Fraction of revised-sheet pixels covered by both revisions.
    pub common_fraction: f64,
    /// Revised ink pixels outside common coverage (not compared, not "added").
    pub revised_ink_outside_coverage: u64,
    /// Original ink pixels that fall outside the revised sheet (not "removed").
    pub original_ink_outside_coverage: u64,
    /// Pixels excluded by user ignore regions.
    pub ignored_pixels: u64,
    /// Candidate regions discarded as presentation-only slivers (below the
    /// significance distance). Kept as a count so suppression is visible.
    pub suppressed_sliver_regions: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct StageTimings {
    pub import_ms: f64,
    pub registration_ms: f64,
    pub diff_ms: f64,
    #[serde(default)]
    pub vector_text_ms: f64,
    pub total_ms: f64,
}

/// Complete, serializable outcome of comparing one sheet pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonResult {
    pub schema_version: u32,
    pub engine_version: String,
    pub comparison_id: String,
    pub original: SourceRef,
    pub revised: SourceRef,
    pub settings: ComparisonSettings,
    pub registration: RegistrationReport,
    pub coverage: CoverageStats,
    pub changes: Vec<ChangeRecord>,
    /// False when registration is unreliable: the change list must not be
    /// presented as authoritative.
    pub authoritative: bool,
    pub warnings: Vec<String>,
    pub timings: StageTimings,
    pub created_at_ms: u64,
    #[serde(default)]
    pub analysis: AnalysisSummary,
}

impl ComparisonResult {
    pub fn count(&self, category: ChangeCategory) -> usize {
        self.changes.iter().filter(|c| c.category == category).count()
    }
}

/// Deterministic identifier: `prefix-` followed by 16 hex chars of SHA-256 over `parts`.
pub fn stable_id(prefix: &str, parts: &[&str]) -> String {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p.as_bytes());
        h.update([0u8]);
    }
    format!("{prefix}-{}", &hex::encode(h.finalize())[..16])
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_id_is_deterministic() {
        assert_eq!(stable_id("chg", &["a", "b"]), stable_id("chg", &["a", "b"]));
        assert_ne!(stable_id("chg", &["a", "b"]), stable_id("chg", &["ab", ""]));
    }

    #[test]
    fn settings_roundtrip_json() {
        let s = ComparisonSettings::default();
        let j = serde_json::to_string(&s).unwrap();
        let back: ComparisonSettings = serde_json::from_str(&j).unwrap();
        assert_eq!(s, back);
    }
}
