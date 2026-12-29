// TypeScript mirror of `crates/contracts` (serde field names are snake_case).
// Keep in sync with SCHEMA_VERSION in Rust.
export const SCHEMA_VERSION = 2;

export interface Rect { x0: number; y0: number; x1: number; y1: number }
export interface Point { x: number; y: number }
export interface SimilarityTransform { a: number; b: number; tx: number; ty: number }

export type ChangeCategory =
  | "added" | "removed" | "modified" | "moved_candidate"
  | "dimension_annotation_changed" | "text_changed" | "specification_changed"
  | "presentation_only" | "unclassified" | "requires_review";

export type ReviewStatus = "pending" | "confirmed" | "dismissed" | "requires_clarification" | "resolved";
export type RegistrationQuality = "reliable" | "questionable" | "unreliable";

export interface SourceRef {
  file_name: string; sha256: string; format: string; page_index: number; page_count: number;
  width_px: number; height_px: number; dpi: number | null; content_kind: string;
}

export interface ComparisonSettings {
  render_dpi: number; tolerance_px: number; significance_px: number; group_distance_px: number;
  min_region_pixels: number; ink_contrast: number; denoise: boolean; ignore_regions: Rect[];
  manual_transform: SimilarityTransform | null;
  vector_compare: boolean; vector_tolerance_px: number; text_compare: boolean;
  /** PDF layers turned on or off by the reviewer (absent: each file's defaults). */
  layers?: { name: string; visible: boolean }[];
}

export interface RegistrationReport {
  transform: SimilarityTransform; inverse_transform: SimilarityTransform;
  kind: "identity" | "translation" | "similarity" | "manual"; method: string;
  scale: number; rotation_deg: number; inlier_ratio: number; median_residual_px: number;
  p90_residual_px: number; overlap_coverage: number; quality: RegistrationQuality; warnings: string[];
}

export interface ReviewComment { author: string; text: string; created_at_ms: number }
export interface ReviewEvent { author: string; from: ReviewStatus; to: ReviewStatus; at_ms: number }

export interface ChangeRecord {
  id: string; original_revision: string; revised_revision: string; sheet_id: string;
  bounds_revised: Rect; bounds_original: Rect; category: ChangeCategory;
  method: "raster" | "vector" | "text" | "manual"; confidence: number; uncertainty_notes: string[];
  origin: "machine" | "human"; review_status: ReviewStatus; review_history: ReviewEvent[];
  comments: ReviewComment[];
  measurements: { added_pixels: number; removed_pixels: number; mean_separation_px: number; displacement_px: Point | null };
  related_ids: string[]; created_at_ms: number; modified_at_ms: number;
  evidence_methods: ("raster" | "vector" | "text" | "manual")[];
  text: TextChange | null;
}

export interface TextChange { before: string | null; after: string | null; numeric: boolean }

export interface AnalysisSummary {
  raster: boolean; vector: boolean; text: boolean;
  original_segments: number; revised_segments: number; original_glyphs: number; revised_glyphs: number;
  notes: string[];
}

export interface ComparisonResult {
  schema_version: number; engine_version: string; comparison_id: string;
  original: SourceRef; revised: SourceRef; settings: ComparisonSettings;
  registration: RegistrationReport;
  coverage: { common_fraction: number; revised_ink_outside_coverage: number; original_ink_outside_coverage: number; ignored_pixels: number; suppressed_sliver_regions: number };
  changes: ChangeRecord[]; authoritative: boolean; warnings: string[];
  timings: { import_ms: number; registration_ms: number; diff_ms: number; vector_text_ms: number; total_ms: number };
  created_at_ms: number;
  analysis: AnalysisSummary;
}

export interface PageInfo {
  index: number; width: number; height: number; unit: string; rotation_deg: number;
  content_kind: string; dpi: number | null; path_operations: number; text_operations: number; xobject_operations: number;
}
export interface DocumentInfo { file_name: string; sha256: string; format: string; byte_size: number; pages: PageInfo[] }

export const CATEGORY_LABEL: Record<ChangeCategory, string> = {
  added: "Added", removed: "Removed", modified: "Modified", moved_candidate: "Moved (candidate)",
  dimension_annotation_changed: "Dimension changed", text_changed: "Text changed",
  specification_changed: "Specification changed", presentation_only: "Presentation only",
  unclassified: "Unclassified", requires_review: "Requires review",
};

/** Single-letter glyph shown next to every change so category never relies on colour alone. */
export const CATEGORY_GLYPH: Record<ChangeCategory, string> = {
  added: "A", removed: "R", modified: "M", moved_candidate: "V", dimension_annotation_changed: "D",
  text_changed: "T", specification_changed: "S", presentation_only: "P", unclassified: "U", requires_review: "?",
};

export const REVIEW_LABEL: Record<ReviewStatus, string> = {
  pending: "Pending", confirmed: "Confirmed", dismissed: "Dismissed",
  requires_clarification: "Requires clarification", resolved: "Resolved",
};

// ---- Project file (crates/project-format) ----

export interface ReportSettings { author: string; include_dismissed: boolean; default_format: "csv" | "json" }

export interface ProjectInfo {
  projectId: string; name: string; path: string | null; dirty: boolean;
  report: ReportSettings;
  /** Authoritative records, in display order. */
  comparisons: ComparisonResult[];
  /** Comparisons whose evidence rasters are loaded in this session. */
  evidenceReady: string[];
  embeddedBytes: number;
}

export interface OpenedProject { project: ProjectInfo; notes: string[]; recoveredFromBackup: boolean }
export interface EvidenceCheck { comparisonId: string; matchesSaved: boolean; note: string | null }
export interface RecoveryEntry { projectId: string; name: string; originalPath: string | null; autosavedAtMs: number; comparisons: number }

/** Sheet matching between two drawing sets (`crates/sheet-matching`). */
export interface SheetSummary { page_index: number; sheet_id: string | null; width: number; height: number; word_count: number }
export interface SheetPair { original_page: number; revised_page: number; score: number; reasons: string[]; needs_review: boolean }
export interface SetMatch {
  original: SheetSummary[]; revised: SheetSummary[]; pairs: SheetPair[];
  unmatched_original: number[]; unmatched_revised: number[]; notes: string[];
}
