//! Raster comparison baseline (see `docs/COMPARISON_SPECIFICATION.md`).
//!
//! The original sheet is warped into the revised sheet's frame with the
//! registration transform. Ink that has no ink on the other revision within
//! `tolerance_px` is a candidate change. Distance-based tolerance (rather
//! than pixel subtraction) absorbs anti-aliasing, DPI resampling, line-weight
//! and sub-pixel registration residue without erasing thin-line changes.

mod layers;

pub use layers::{render_changes_only, render_heatmap, render_overlay, Rgba};

use plandiff_contracts::{
    now_ms, stable_id, ChangeCategory, ChangeMeasurements, ChangeRecord, ComparisonSettings, CoverageStats,
    DetectionMethod, Point, RecordOrigin, Rect, RegistrationQuality, RegistrationReport, ReviewStatus,
};
use plandiff_image::{connected_components, distance_transform, faint_ink_mask, ink_mask, warp_similarity, DistanceField, Gray, Mask};

/// Identity of the sheet pair, used for record identifiers and provenance.
#[derive(Debug, Clone)]
pub struct PairIdentity {
    pub original_revision: String,
    pub revised_revision: String,
    pub sheet_id: String,
    pub original_sha256: String,
    pub revised_sha256: String,
}

/// Evidence rasters, all in the revised sheet's pixel frame.
pub struct DiffLayers {
    pub aligned_original: Gray,
    /// Revised pixels covered by both sheets (after ignore regions).
    pub coverage: Mask,
    pub ink_original: Mask,
    pub ink_revised: Mask,
    /// Raw candidate change pixels before grouping/filtering (kept as evidence).
    pub raw_added: Mask,
    pub raw_removed: Mask,
    /// Change pixels that belong to a reported change record.
    pub added: Mask,
    pub removed: Mask,
    pub separation_added: DistanceField,
    pub separation_removed: DistanceField,
}

pub struct DiffOutput {
    pub changes: Vec<ChangeRecord>,
    pub coverage: CoverageStats,
    pub layers: DiffLayers,
}

struct Region {
    added: u32,
    removed: u32,
    bbox: Option<(usize, usize, usize, usize)>,
    sum_a: (f64, f64),
    sum_r: (f64, f64),
    sep_sum: f64,
    sep_max: f32,
    added_px: Vec<u32>,
    removed_px: Vec<u32>,
    near_boundary: bool,
}

impl Region {
    fn new() -> Self {
        Self { added: 0, removed: 0, bbox: None, sum_a: (0.0, 0.0), sum_r: (0.0, 0.0), sep_sum: 0.0, sep_max: 0.0, added_px: vec![], removed_px: vec![], near_boundary: false }
    }
    fn grow(&mut self, x: usize, y: usize) {
        self.bbox = Some(match self.bbox {
            None => (x, y, x, y),
            Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
        });
    }
    fn rect(&self) -> Rect {
        let (x0, y0, x1, y1) = self.bbox.unwrap_or((0, 0, 0, 0));
        Rect::new(x0 as f64, y0 as f64, (x1 + 1) as f64, (y1 + 1) as f64)
    }
    fn total(&self) -> u32 {
        self.added + self.removed
    }
}

/// Remove connected specks smaller than `min` pixels (scan noise). Thin lines
/// survive because they are long, unlike morphological opening.
fn drop_specks(mask: &Mask, min: u32) -> Mask {
    if min <= 1 {
        return mask.clone();
    }
    let (labels, comps) = connected_components(mask);
    let keep: Vec<bool> = comps.iter().map(|c| c.pixels >= min).collect();
    let mut out = Mask::new(mask.w, mask.h);
    for (i, &l) in labels.iter().enumerate() {
        if l != 0 && keep[(l - 1) as usize] {
            out.data[i] = 1;
        }
    }
    out
}

/// Fraction of `from` pixels that, shifted by `d`, land within 1.5 px of `to` ink.
fn shape_agreement(from: &[u32], w: usize, to_field: &DistanceField, d: (f64, f64)) -> f64 {
    if from.is_empty() {
        return 0.0;
    }
    let step = (from.len() / 2000).max(1);
    let (mut hit, mut n) = (0usize, 0usize);
    for &i in from.iter().step_by(step) {
        let (x, y) = ((i as usize % w) as f64 + d.0, (i as usize / w) as f64 + d.1);
        n += 1;
        if to_field.dist_at(x, y).is_some_and(|v| v <= 1.5) {
            hit += 1;
        }
    }
    hit as f64 / n as f64
}

fn mask_from_pixels(w: usize, h: usize, px: &[u32]) -> Mask {
    let mut m = Mask::new(w, h);
    for &i in px {
        m.data[i as usize] = 1;
    }
    m
}

/// Inputs for turning change-pixel masks into change records. Shared by the
/// raster and vector comparisons so both classify changes identically.
pub struct RecordParams<'a> {
    pub w: usize,
    pub h: usize,
    pub added: &'a Mask,
    pub removed: &'a Mask,
    /// Separation (px) of an added / removed pixel from the other revision.
    pub sep_added: &'a (dyn Fn(usize) -> f32 + Sync),
    pub sep_removed: &'a (dyn Fn(usize) -> f32 + Sync),
    /// Pixels outside this mask are near the edge of the common area.
    pub boundary: &'a Mask,
    pub group_distance_px: f64,
    pub min_region_pixels: u32,
    pub significance_px: f64,
    pub tolerance_px: f64,
    /// Pixel count at which region size stops lowering confidence (~63%).
    pub size_scale: f64,
    pub method: DetectionMethod,
    pub registration: &'a RegistrationReport,
    pub identity: &'a PairIdentity,
}

pub struct RecordOutput {
    pub changes: Vec<ChangeRecord>,
    pub added: Mask,
    pub removed: Mask,
    pub suppressed: u32,
}

/// Group change pixels, filter by size and significance, classify (added,
/// removed, modified, moved candidate) and build records.
pub fn build_records(p: &RecordParams<'_>) -> RecordOutput {
    let (w, h) = (p.w, p.h);
    let (added, removed) = (p.added, p.removed);
    // Group nearby change pixels into regions.
    let changed = added.or(&removed);
    let grouped = changed.dilate_disk(p.group_distance_px / 2.0);
    let (labels, comps) = connected_components(&grouped);
    let mut regions: Vec<Region> = (0..comps.len()).map(|_| Region::new()).collect();
    for i in 0..w * h {
        let l = labels[i];
        if l == 0 || changed.data[i] == 0 {
            continue;
        }
        let r = &mut regions[(l - 1) as usize];
        let (x, y) = (i % w, i / w);
        r.grow(x, y);
        if p.boundary.data[i] == 0 {
            r.near_boundary = true;
        }
        if added.data[i] != 0 {
            r.added += 1;
            r.sum_a.0 += x as f64;
            r.sum_a.1 += y as f64;
            let d = (p.sep_added)(i);
            r.sep_sum += d as f64;
            r.sep_max = r.sep_max.max(d);
            r.added_px.push(i as u32);
        }
        if removed.data[i] != 0 {
            r.removed += 1;
            r.sum_r.0 += x as f64;
            r.sum_r.1 += y as f64;
            let d = (p.sep_removed)(i);
            r.sep_sum += d as f64;
            r.sep_max = r.sep_max.max(d);
            r.removed_px.push(i as u32);
        }
    }
    regions.retain(|r| r.total() >= p.min_region_pixels.max(1));
    let before = regions.len();
    regions.retain(|r| r.sep_max as f64 >= p.significance_px);
    let suppressed = (before - regions.len()) as u32;

    let base_conf = match p.registration.quality {
        RegistrationQuality::Reliable => 0.92,
        RegistrationQuality::Questionable => 0.6,
        RegistrationQuality::Unreliable => 0.25,
    };
    let now = now_ms();
    let make_id = |r: &Rect, cat: ChangeCategory| {
        stable_id(
            "chg",
            &[
                &p.identity.original_sha256,
                &p.identity.revised_sha256,
                &p.identity.sheet_id,
                &format!("{:.0},{:.0},{:.0},{:.0}", r.x0, r.y0, r.x1, r.y1),
                cat.label(),
            ],
        )
    };

    struct Draft {
        region: usize,
        category: ChangeCategory,
        notes: Vec<String>,
        displacement: Option<Point>,
        related: Vec<usize>,
    }
    let mut drafts: Vec<Draft> = Vec::new();
    for (k, r) in regions.iter().enumerate() {
        let mut notes = Vec::new();
        let (a, rm) = (r.added as f64, r.removed as f64);
        let mut displacement = None;
        let category = if r.removed == 0 {
            ChangeCategory::Added
        } else if r.added == 0 {
            ChangeCategory::Removed
        } else {
            let ratio = a.min(rm) / a.max(rm);
            let ca = (r.sum_a.0 / a, r.sum_a.1 / a);
            let cr = (r.sum_r.0 / rm, r.sum_r.1 / rm);
            let d = (ca.0 - cr.0, ca.1 - cr.1);
            let moved = ratio >= 0.6 && {
                let field = distance_transform(&mask_from_pixels(w, h, &r.added_px));
                shape_agreement(&r.removed_px, w, &field, d) >= 0.6
            };
            if moved {
                displacement = Some(Point::new(d.0, d.1));
                notes.push(format!(
                    "Content of matching shape was removed and re-added {:.1} px away; confirm it is the same element.",
                    (d.0 * d.0 + d.1 * d.1).sqrt()
                ));
                ChangeCategory::MovedCandidate
            } else {
                ChangeCategory::Modified
            }
        };
        drafts.push(Draft { region: k, category, notes, displacement, related: vec![] });
    }

    // Moves across separate regions: pair similar removed/added regions.
    let removed_idx: Vec<usize> = (0..drafts.len()).filter(|&i| drafts[i].category == ChangeCategory::Removed).collect();
    let added_idx: Vec<usize> = (0..drafts.len()).filter(|&i| drafts[i].category == ChangeCategory::Added).collect();
    let mut used = vec![false; drafts.len()];
    for &ri in &removed_idx {
        let rr = &regions[drafts[ri].region];
        let (rrect, rc) = (rr.rect(), (rr.sum_r.0 / rr.removed as f64, rr.sum_r.1 / rr.removed as f64));
        let mut best: Option<(usize, f64, (f64, f64))> = None;
        for &ai in &added_idx {
            if used[ai] {
                continue;
            }
            let ar = &regions[drafts[ai].region];
            let arect = ar.rect();
            let ratio = (ar.added as f64).min(rr.removed as f64) / (ar.added as f64).max(rr.removed as f64);
            let similar_box = (arect.width() - rrect.width()).abs() <= 0.25 * rrect.width().max(arect.width()) + 3.0
                && (arect.height() - rrect.height()).abs() <= 0.25 * rrect.height().max(arect.height()) + 3.0;
            if ratio < 0.7 || !similar_box {
                continue;
            }
            let ac = (ar.sum_a.0 / ar.added as f64, ar.sum_a.1 / ar.added as f64);
            let d = (ac.0 - rc.0, ac.1 - rc.1);
            let dist = (d.0 * d.0 + d.1 * d.1).sqrt();
            if dist > 0.25 * (w.max(h) as f64) {
                continue;
            }
            let field = distance_transform(&mask_from_pixels(w, h, &ar.added_px));
            let agree = shape_agreement(&rr.removed_px, w, &field, d);
            if agree >= 0.7 && best.is_none_or(|b| agree > b.1) {
                best = Some((ai, agree, d));
            }
        }
        if let Some((ai, _, d)) = best {
            used[ai] = true;
            for (i, other) in [(ri, ai), (ai, ri)] {
                drafts[i].category = ChangeCategory::MovedCandidate;
                drafts[i].displacement = Some(Point::new(d.0, d.1));
                drafts[i].related.push(other);
                drafts[i].notes.push(format!(
                    "Possible move of {:.0} px: matching content was removed at one location and added at the other. Treated as a candidate, not a confirmed move.",
                    (d.0 * d.0 + d.1 * d.1).sqrt()
                ));
            }
        }
    }

    let rects: Vec<Rect> = drafts.iter().map(|d| regions[d.region].rect()).collect();
    let ids: Vec<String> = drafts.iter().zip(&rects).map(|(d, r)| make_id(r, d.category)).collect();
    let inv = p.registration.inverse_transform;
    let mut changes: Vec<ChangeRecord> = drafts
        .iter()
        .enumerate()
        .map(|(k, d)| {
            let r = &regions[d.region];
            let total = r.total() as f64;
            let mean_sep = r.sep_sum / total;
            let size_f = 1.0 - (-total / p.size_scale).exp();
            let sep_f = (mean_sep / (2.0 * p.tolerance_px)).min(1.0);
            let mut conf = base_conf * (0.5 + 0.5 * size_f) * (0.6 + 0.4 * sep_f);
            let mut notes = d.notes.clone();
            if r.near_boundary {
                conf *= 0.7;
                notes.push("Close to the edge of the common sheet area; may be caused by partial overlap.".into());
            }
            if mean_sep < 1.5 * p.tolerance_px {
                notes.push("Separation is close to the comparison tolerance; may be a line-weight or alignment difference.".into());
            }
            if p.registration.quality != RegistrationQuality::Reliable {
                notes.push("Registration is not reliable for this sheet pair.".into());
            }
            let rect = rects[k];
            ChangeRecord {
                id: ids[k].clone(),
                original_revision: p.identity.original_revision.clone(),
                revised_revision: p.identity.revised_revision.clone(),
                sheet_id: p.identity.sheet_id.clone(),
                bounds_revised: rect,
                bounds_original: inv.apply_rect_bbox(&rect),
                category: d.category,
                method: p.method,
                confidence: (conf * 1000.0).round() / 1000.0,
                uncertainty_notes: notes,
                origin: RecordOrigin::Machine,
                review_status: ReviewStatus::Pending,
                review_history: vec![],
                comments: vec![],
                measurements: ChangeMeasurements {
                    added_pixels: r.added,
                    removed_pixels: r.removed,
                    mean_separation_px: (mean_sep * 100.0).round() / 100.0,
                    displacement_px: d.displacement,
                },
                related_ids: d.related.iter().map(|&j| ids[j].clone()).collect(),
                evidence_methods: vec![p.method],
                text: None,
                created_at_ms: now,
                modified_at_ms: now,
            }
        })
        .collect();
    // Reading order: top-to-bottom bands, then left-to-right.
    changes.sort_by(|a, b| {
        let band = |r: &Rect| (r.y0 / 64.0).floor() as i64;
        band(&a.bounds_revised)
            .cmp(&band(&b.bounds_revised))
            .then(a.bounds_revised.x0.total_cmp(&b.bounds_revised.x0))
    });

    // Keep only the pixels of reported regions in the final evidence masks.
    let mut final_added = Mask::new(w, h);
    let mut final_removed = Mask::new(w, h);
    for r in &regions {
        for &i in &r.added_px {
            final_added.data[i as usize] = 1;
        }
        for &i in &r.removed_px {
            final_removed.data[i as usize] = 1;
        }
    }

    RecordOutput { changes, added: final_added, removed: final_removed, suppressed }
}

/// Compare an original sheet against a revised sheet given a registration.
pub fn compare(
    original: &Gray,
    revised: &Gray,
    registration: &RegistrationReport,
    settings: &ComparisonSettings,
    identity: &PairIdentity,
) -> DiffOutput {
    compare_with(original, revised, registration, settings, identity, false)
}

/// [`compare`] with hysteresis: when `faint_hysteresis` is set, ink in one
/// revision counts as missing from the other only when the other has not even
/// faint ink (half the contrast) nearby. Used for enlarged low-resolution
/// images, where thin and light lines hover around the threshold after
/// resampling and compression; left off for sharp sources, where it would hide
/// small stroke edits such as one changed digit.
pub fn compare_with(
    original: &Gray,
    revised: &Gray,
    registration: &RegistrationReport,
    settings: &ComparisonSettings,
    identity: &PairIdentity,
    faint_hysteresis: bool,
) -> DiffOutput {
    let (w, h) = (revised.w, revised.h);
    let (aligned, raw_cov) = warp_similarity(original, &registration.transform, w, h);
    // Pixels at the very border of the warped sheet are interpolation artefacts.
    let mut coverage = raw_cov.erode(2);
    let mut ignored = 0u64;
    for r in &settings.ignore_regions {
        let x0 = r.x0.max(0.0).floor() as usize;
        let y0 = r.y0.max(0.0).floor() as usize;
        let x1 = (r.x1.ceil() as usize).min(w);
        let y1 = (r.y1.ceil() as usize).min(h);
        for y in y0..y1 {
            for x in x0..x1 {
                if coverage.get(x, y) {
                    ignored += 1;
                }
                coverage.set(x, y, false);
            }
        }
    }

    let ink_a = ink_mask(&aligned, settings.ink_contrast);
    let ink_b = ink_mask(revised, settings.ink_contrast);
    let (field_a, field_b) = if faint_hysteresis {
        let faint = (settings.ink_contrast / 2).max(1);
        (distance_transform(&faint_ink_mask(&aligned, faint).or(&ink_a)), distance_transform(&faint_ink_mask(revised, faint).or(&ink_b)))
    } else {
        (distance_transform(&ink_a), distance_transform(&ink_b))
    };
    let tol2 = (settings.tolerance_px * settings.tolerance_px) as f32;

    let mut raw_added = Mask::new(w, h);
    let mut raw_removed = Mask::new(w, h);
    for i in 0..w * h {
        if coverage.data[i] == 0 {
            continue;
        }
        if ink_b.data[i] != 0 && field_a.dist2[i] > tol2 {
            raw_added.data[i] = 1;
        }
        if ink_a.data[i] != 0 && field_b.dist2[i] > tol2 {
            raw_removed.data[i] = 1;
        }
    }
    let speck = if settings.denoise { 4 } else { 1 };
    let added = drop_specks(&raw_added, speck);
    let removed = drop_specks(&raw_removed, speck);

    let boundary = raw_cov.erode(2 + settings.tolerance_px.ceil() as usize + 2);
    let sep_a = |i: usize| field_a.dist2[i].sqrt();
    let sep_b = |i: usize| field_b.dist2[i].sqrt();
    let rec = build_records(&RecordParams {
        w,
        h,
        added: &added,
        removed: &removed,
        sep_added: &sep_a,
        sep_removed: &sep_b,
        boundary: &boundary,
        group_distance_px: settings.group_distance_px,
        min_region_pixels: settings.min_region_pixels,
        significance_px: settings.significance_px,
        tolerance_px: settings.tolerance_px,
        size_scale: 40.0,
        method: DetectionMethod::Raster,
        registration,
        identity,
    });
    let (changes, final_added, final_removed, suppressed) = (rec.changes, rec.added, rec.removed, rec.suppressed);

    // Coverage statistics.
    let common = coverage.count();
    let outside_b = ink_b.and_not(&raw_cov).count();
    let ink_orig_full = ink_mask(original, settings.ink_contrast);
    let t = registration.transform;
    let mut outside_a = 0u64;
    for (i, &v) in ink_orig_full.data.iter().enumerate() {
        if v != 0 {
            let p = t.apply(Point::new((i % original.w) as f64, (i / original.w) as f64));
            if p.x < 0.0 || p.y < 0.0 || p.x >= w as f64 || p.y >= h as f64 {
                outside_a += 1;
            }
        }
    }

    DiffOutput {
        changes,
        coverage: CoverageStats {
            common_fraction: common as f64 / (w * h) as f64,
            revised_ink_outside_coverage: outside_b,
            original_ink_outside_coverage: outside_a,
            ignored_pixels: ignored,
            suppressed_sliver_regions: suppressed,
        },
        layers: DiffLayers {
            aligned_original: aligned,
            coverage,
            ink_original: ink_a,
            ink_revised: ink_b,
            raw_added,
            raw_removed,
            added: final_added,
            removed: final_removed,
            separation_added: field_a,
            separation_removed: field_b,
        },
    }
}
