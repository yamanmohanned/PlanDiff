//! Change fusion. Raster, vector and text analyses each produce evidence; this
//! crate merges evidence that refers to the same place into one record, picks
//! the most specific category the evidence supports, and keeps every source.
//!
//! Precedence for the primary method and category: text (exact strings), then
//! vector (exact geometry), then raster (rendered pixels). Nothing is
//! classified beyond what the evidence shows; conflicting geometry categories
//! become `Modified`.

use plandiff_contracts::{
    now_ms, stable_id, ChangeCategory, ChangeMeasurements, ChangeRecord, DetectionMethod, Point, RecordOrigin, Rect,
    RegistrationReport, ReviewStatus, TextChange,
};
use plandiff_raster_diff::PairIdentity;
use plandiff_text_diff::{TextDiff, TextDiffKind};

/// Evidence boxes closer than this (px) describe the same change.
pub const MERGE_DISTANCE_PX: f64 = 6.0;

pub struct FusionInput<'a> {
    pub raster: Vec<ChangeRecord>,
    pub vector: Option<Vec<ChangeRecord>>,
    pub text: Option<Vec<TextDiff>>,
    pub registration: &'a RegistrationReport,
    pub identity: &'a PairIdentity,
}

enum Item {
    Record(ChangeRecord),
    Text(TextDiff),
}

impl Item {
    fn bounds(&self) -> Rect {
        match self {
            Item::Record(r) => r.bounds_revised,
            Item::Text(t) => t.bounds,
        }
    }
    fn method(&self) -> DetectionMethod {
        match self {
            Item::Record(r) => r.method,
            Item::Text(_) => DetectionMethod::Text,
        }
    }
}

fn find(p: &mut [usize], mut i: usize) -> usize {
    while p[i] != i {
        p[i] = p[p[i]];
        i = p[i];
    }
    i
}

pub fn fuse(input: FusionInput<'_>) -> Vec<ChangeRecord> {
    let vector_ran = input.vector.is_some();
    let text_ran = input.text.is_some();
    let mut items: Vec<Item> = input.raster.into_iter().map(Item::Record).collect();
    if let Some(v) = input.vector {
        items.extend(v.into_iter().map(Item::Record));
    }
    if let Some(t) = input.text {
        items.extend(t.into_iter().map(Item::Text));
    }
    let n = items.len();
    let mut parent: Vec<usize> = (0..n).collect();
    let boxes: Vec<Rect> = items.iter().map(|i| i.bounds().inflate(MERGE_DISTANCE_PX / 2.0)).collect();
    for i in 0..n {
        for j in i + 1..n {
            if boxes[i].intersects(&boxes[j]) {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                if a != b {
                    parent[a] = b;
                }
            }
        }
    }
    let mut clusters: Vec<Vec<usize>> = Vec::new();
    let mut root_to_cluster = std::collections::HashMap::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        let c = *root_to_cluster.entry(r).or_insert_with(|| {
            clusters.push(Vec::new());
            clusters.len() - 1
        });
        clusters[c].push(i);
    }

    // Old record id -> cluster index, to carry move links across.
    let mut old_to_cluster = std::collections::HashMap::new();
    for (c, members) in clusters.iter().enumerate() {
        for &i in members {
            if let Item::Record(r) = &items[i] {
                old_to_cluster.insert(r.id.clone(), c);
            }
        }
    }

    let now = now_ms();
    let mut drafts: Vec<(ChangeRecord, Vec<usize>)> = Vec::new();
    for (c, members) in clusters.iter().enumerate() {
        let texts: Vec<&TextDiff> = members.iter().filter_map(|&i| if let Item::Text(t) = &items[i] { Some(t) } else { None }).collect();
        let records_of = |m: DetectionMethod| -> Vec<&ChangeRecord> {
            members.iter().filter_map(|&i| if let Item::Record(r) = &items[i] { (r.method == m).then_some(r) } else { None }).collect()
        };
        let vec_r = records_of(DetectionMethod::Vector);
        let ras_r = records_of(DetectionMethod::Raster);
        let mut methods: Vec<DetectionMethod> = Vec::new();
        for &i in members {
            let m = items[i].method();
            if !methods.contains(&m) {
                methods.push(m);
            }
        }
        methods.sort_by_key(|m| match m {
            DetectionMethod::Text => 0,
            DetectionMethod::Vector => 1,
            DetectionMethod::Raster => 2,
            DetectionMethod::Manual => 3,
        });
        let bounds = members.iter().map(|&i| items[i].bounds()).reduce(|a, b| a.union(&b)).expect("non-empty cluster");
        let mut notes: Vec<String> = Vec::new();
        let geometry = if !vec_r.is_empty() { &vec_r } else { &ras_r };
        let geo_category = |rs: &[&ChangeRecord]| -> Option<ChangeCategory> {
            let first = rs.first()?.category;
            Some(if rs.iter().all(|r| r.category == first) { first } else { ChangeCategory::Modified })
        };

        let (category, text) = if !texts.is_empty() {
            let numeric = texts.iter().all(|t| t.numeric);
            let cat = if numeric { ChangeCategory::DimensionAnnotationChanged } else { ChangeCategory::TextChanged };
            // Reading order (top to bottom, then left to right), joined with spaces.
            let mut ordered = texts.clone();
            ordered.sort_by(|a, b| {
                let row = |t: &TextDiff| (t.bounds.center().y / t.bounds.height().max(1.0)).round() as i64;
                row(a).cmp(&row(b)).then(a.bounds.x0.total_cmp(&b.bounds.x0))
            });
            let join = |f: &dyn Fn(&TextDiff) -> Option<String>| -> Option<String> {
                let v: Vec<String> = ordered.iter().filter_map(|t| f(t)).collect();
                (!v.is_empty()).then(|| v.join(" "))
            };
            let before = join(&|t: &TextDiff| t.before.clone());
            let after = join(&|t: &TextDiff| t.after.clone());
            if texts.iter().any(|t| t.kind != TextDiffKind::Changed) {
                notes.push("Text was added or removed rather than edited in place.".into());
            }
            if numeric {
                notes.push("The written value changed. PlanDiff does not verify that it matches the drawn geometry.".into());
            }
            let text_area = texts.iter().map(|t| t.bounds.inflate(4.0)).reduce(|a, b| a.union(&b)).expect("texts");
            if geometry.iter().any(|r| r.bounds_revised.intersection(&text_area).map(|x| x.area()).unwrap_or(0.0) < 0.5 * r.bounds_revised.area()) {
                notes.push("Drawing geometry also changed next to this text; review both.".into());
            }
            (cat, Some(TextChange { before, after, numeric }))
        } else {
            (geo_category(geometry).unwrap_or(ChangeCategory::Unclassified), None)
        };

        // Measurements come from the most exact geometric evidence.
        let mut m = ChangeMeasurements::default();
        let mut sep_weight = 0.0;
        for r in geometry.iter() {
            m.added_pixels += r.measurements.added_pixels;
            m.removed_pixels += r.measurements.removed_pixels;
            let wgt = (r.measurements.added_pixels + r.measurements.removed_pixels) as f64;
            m.mean_separation_px += r.measurements.mean_separation_px * wgt;
            sep_weight += wgt;
            if m.displacement_px.is_none() {
                m.displacement_px = r.measurements.displacement_px;
            }
        }
        if sep_weight > 0.0 {
            m.mean_separation_px = (m.mean_separation_px / sep_weight * 100.0).round() / 100.0;
        }

        let mut confidence: f64 = members
            .iter()
            .filter_map(|&i| if let Item::Record(r) = &items[i] { Some(r.confidence) } else { None })
            .fold(if texts.is_empty() { 0.0 } else { 0.95 }, f64::max);
        for &i in members {
            if let Item::Record(r) = &items[i] {
                for note in &r.uncertainty_notes {
                    if !notes.contains(note) {
                        notes.push(note.clone());
                    }
                }
            }
        }
        if methods.len() >= 2 {
            confidence = (confidence + 0.05).min(0.99);
        } else if methods == [DetectionMethod::Raster] && (vector_ran || text_ran) {
            confidence *= 0.7;
            notes.push(
                "Seen in the rendered image only: the native vector geometry and text show no change here (possible embedded image, rendering difference or unextractable content).".into(),
            );
        }
        if methods == [DetectionMethod::Vector] {
            notes.push("Found in native geometry only; the change is below what is visible at the comparison resolution.".into());
        }
        let links: Vec<usize> = members
            .iter()
            .filter_map(|&i| if let Item::Record(r) = &items[i] { Some(r.related_ids.clone()) } else { None })
            .flatten()
            .filter_map(|id| old_to_cluster.get(&id).copied())
            .filter(|&o| o != c)
            .collect();
        let rec = ChangeRecord {
            id: String::new(),
            original_revision: input.identity.original_revision.clone(),
            revised_revision: input.identity.revised_revision.clone(),
            sheet_id: input.identity.sheet_id.clone(),
            bounds_revised: bounds,
            bounds_original: input.registration.inverse_transform.apply_rect_bbox(&bounds),
            category,
            method: methods[0],
            confidence: (confidence * 1000.0).round() / 1000.0,
            uncertainty_notes: notes,
            origin: RecordOrigin::Machine,
            review_status: ReviewStatus::Pending,
            review_history: vec![],
            comments: vec![],
            measurements: m,
            related_ids: vec![],
            evidence_methods: methods,
            text,
            created_at_ms: now,
            modified_at_ms: now,
        };
        drafts.push((rec, links));
    }

    let ids: Vec<String> = drafts
        .iter()
        .map(|(r, _)| {
            let b = r.bounds_revised;
            stable_id(
                "chg",
                &[
                    &input.identity.original_sha256,
                    &input.identity.revised_sha256,
                    &input.identity.sheet_id,
                    &format!("{:.0},{:.0},{:.0},{:.0}", b.x0, b.y0, b.x1, b.y1),
                    r.category.label(),
                ],
            )
        })
        .collect();
    let mut out: Vec<ChangeRecord> = drafts
        .into_iter()
        .enumerate()
        .map(|(k, (mut r, links))| {
            r.id = ids[k].clone();
            let mut rel: Vec<String> = links.into_iter().map(|c| ids[c].clone()).collect();
            rel.sort();
            rel.dedup();
            r.related_ids = rel;
            r
        })
        .collect();
    out.sort_by(|a, b| {
        let band = |r: &Rect| (r.y0 / 64.0).floor() as i64;
        band(&a.bounds_revised).cmp(&band(&b.bounds_revised)).then(a.bounds_revised.x0.total_cmp(&b.bounds_revised.x0))
    });
    out
}

/// Convenience for tests: a point-sized box.
pub fn point_rect(p: Point, r: f64) -> Rect {
    Rect::new(p.x - r, p.y - r, p.x + r, p.y + r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plandiff_contracts::{RegistrationQuality, SimilarityTransform, TransformKind};

    fn reg() -> RegistrationReport {
        RegistrationReport {
            transform: SimilarityTransform::IDENTITY,
            inverse_transform: SimilarityTransform::IDENTITY,
            kind: TransformKind::Identity,
            method: "test".into(),
            scale: 1.0,
            rotation_deg: 0.0,
            inlier_ratio: 1.0,
            median_residual_px: 0.0,
            p90_residual_px: 0.0,
            overlap_coverage: 1.0,
            quality: RegistrationQuality::Reliable,
            warnings: vec![],
        }
    }
    fn ident() -> PairIdentity {
        PairIdentity { original_revision: "A".into(), revised_revision: "B".into(), sheet_id: "S".into(), original_sha256: "a".into(), revised_sha256: "b".into() }
    }
    fn rec(id: &str, m: DetectionMethod, c: ChangeCategory, r: Rect) -> ChangeRecord {
        ChangeRecord {
            id: id.into(),
            original_revision: "A".into(),
            revised_revision: "B".into(),
            sheet_id: "S".into(),
            bounds_revised: r,
            bounds_original: r,
            category: c,
            method: m,
            confidence: 0.9,
            uncertainty_notes: vec![],
            origin: RecordOrigin::Machine,
            review_status: ReviewStatus::Pending,
            review_history: vec![],
            comments: vec![],
            measurements: ChangeMeasurements { added_pixels: 10, removed_pixels: 5, mean_separation_px: 3.0, displacement_px: None },
            related_ids: vec![],
            evidence_methods: vec![m],
            text: None,
            created_at_ms: 0,
            modified_at_ms: 0,
        }
    }

    #[test]
    fn text_evidence_wins_and_sources_are_kept() {
        let r = Rect::new(100.0, 100.0, 160.0, 115.0);
        let out = fuse(FusionInput {
            raster: vec![rec("r1", DetectionMethod::Raster, ChangeCategory::Modified, r)],
            vector: Some(vec![rec("v1", DetectionMethod::Vector, ChangeCategory::Modified, r.inflate(1.0))]),
            text: Some(vec![TextDiff { kind: TextDiffKind::Changed, before: Some("6830".into()), after: Some("6630".into()), bounds: r, numeric: true }]),
            registration: &reg(),
            identity: &ident(),
        });
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].category, ChangeCategory::DimensionAnnotationChanged);
        assert_eq!(out[0].method, DetectionMethod::Text);
        assert_eq!(out[0].evidence_methods, vec![DetectionMethod::Text, DetectionMethod::Vector, DetectionMethod::Raster]);
        let t = out[0].text.as_ref().unwrap();
        assert_eq!((t.before.as_deref(), t.after.as_deref()), (Some("6830"), Some("6630")));
    }

    #[test]
    fn separate_places_stay_separate_and_moves_stay_linked() {
        let mut a = rec("a", DetectionMethod::Vector, ChangeCategory::MovedCandidate, Rect::new(0.0, 0.0, 10.0, 10.0));
        let mut b = rec("b", DetectionMethod::Vector, ChangeCategory::MovedCandidate, Rect::new(200.0, 0.0, 210.0, 10.0));
        a.related_ids = vec!["b".into()];
        b.related_ids = vec!["a".into()];
        let out = fuse(FusionInput { raster: vec![], vector: Some(vec![a, b]), text: Some(vec![]), registration: &reg(), identity: &ident() });
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].related_ids, vec![out[1].id.clone()]);
        assert_eq!(out[1].related_ids, vec![out[0].id.clone()]);
    }

    #[test]
    fn raster_only_on_vector_page_is_marked() {
        let out = fuse(FusionInput {
            raster: vec![rec("r", DetectionMethod::Raster, ChangeCategory::Added, Rect::new(0.0, 0.0, 10.0, 10.0))],
            vector: Some(vec![]),
            text: None,
            registration: &reg(),
            identity: &ident(),
        });
        assert!(out[0].confidence < 0.9 && out[0].uncertainty_notes.iter().any(|n| n.contains("rendered image only")));
    }
}
