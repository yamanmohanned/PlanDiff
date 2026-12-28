//! Pipeline-level tests for the brief's mandatory scenarios.

use super::*;
use plandiff_contracts::{ChangeCategory, RegistrationQuality, TransformKind};
use plandiff_synth::{generate_pair, Degradation, PairSpec, Presentation};

fn run(spec: &PairSpec) -> (Comparison, plandiff_synth::Pair) {
    let pair = generate_pair(spec);
    let a = page_from_raster(pair.original.clone(), "rev-a.png", Some(150.0));
    let b = page_from_raster(pair.revised.clone(), "rev-b.png", Some(150.0));
    let c = compare_pages(a, b, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
    (c, pair)
}

fn detected(c: &Comparison, truth: &plandiff_contracts::Rect) -> bool {
    c.result.changes.iter().any(|ch| ch.bounds_revised.intersects(&truth.inflate(6.0)))
}

#[test]
fn self_comparison_has_no_changes() {
    let pair = generate_pair(&PairSpec::clean(11, 0));
    let a = page_from_raster(pair.original.clone(), "a.png", Some(150.0));
    let b = page_from_raster(pair.original.clone(), "a.png", Some(150.0));
    let c = compare_pages(a, b, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
    assert!(c.result.changes.is_empty(), "{:?}", c.result.changes);
    assert_eq!(c.result.registration.kind, TransformKind::Identity);
    assert!(c.result.authoritative);
}

#[test]
fn clean_changes_are_detected_without_false_positives() {
    let (c, pair) = run(&PairSpec::clean(21, 5));
    for t in &pair.truth {
        assert!(detected(&c, &t.bounds), "missed {} at {:?}", t.description, t.bounds);
    }
    for ch in &c.result.changes {
        assert!(pair.truth.iter().any(|t| ch.bounds_revised.intersects(&t.bounds.inflate(6.0))), "false positive {ch:?}");
    }
}

#[test]
fn rotation_translation_and_dpi_only_produce_no_changes() {
    let mut spec = PairSpec::clean(31, 0);
    spec.presentation = Presentation { scale: 200.0 / 150.0, rotation_deg: 1.2, translate: (14.0, -9.0), stroke_scale: 1.0, ..Default::default() };
    let (c, pair) = run(&spec);
    assert_eq!(c.result.registration.quality, RegistrationQuality::Reliable, "{:?}", c.result.registration);
    let err = c.result.registration.transform.apply(plandiff_contracts::Point::new(900.0, 600.0)).distance(&pair.truth_transform.apply(plandiff_contracts::Point::new(900.0, 600.0)));
    assert!(err < 1.5, "registration error {err}");
    assert!(c.result.changes.is_empty(), "{} false changes: {:?}", c.result.changes.len(), c.result.changes.iter().map(|c| c.bounds_revised).collect::<Vec<_>>());
}

#[test]
fn transformed_changes_are_still_detected() {
    let mut spec = PairSpec::clean(41, 5);
    spec.presentation = Presentation { scale: 1.0, rotation_deg: -0.8, translate: (-20.0, 12.0), stroke_scale: 1.0, ..Default::default() };
    let (c, pair) = run(&spec);
    let found = pair.truth.iter().filter(|t| detected(&c, &t.bounds)).count();
    assert_eq!(found, pair.truth.len());
}

#[test]
fn partial_overlap_is_not_reported_as_removal() {
    let mut spec = PairSpec::clean(51, 0);
    spec.presentation = Presentation { scale: 1.0, crop_right: 0.25, stroke_scale: 1.0, ..Default::default() };
    let (c, _) = run(&spec);
    assert!(c.result.registration.overlap_coverage < 1.0 + 1e-9);
    assert!(c.result.coverage.original_ink_outside_coverage > 0);
    let removals = c.result.changes.iter().filter(|c| c.category == ChangeCategory::Removed).count();
    assert_eq!(removals, 0, "{:?}", c.result.changes);
}

#[test]
fn degraded_scan_keeps_changes() {
    let mut spec = PairSpec::clean(61, 4);
    spec.presentation = Presentation { scale: 1.0, rotation_deg: 0.6, translate: (6.0, 4.0), stroke_scale: 1.0, ..Default::default() };
    spec.degradation = Degradation { noise_sigma: 6.0, speckle: 0.0004, tint: 0.12, jpeg_quality: Some(75) };
    let (c, pair) = run(&spec);
    let found = pair.truth.iter().filter(|t| detected(&c, &t.bounds)).count();
    assert_eq!(found, pair.truth.len(), "changes {:?}", c.result.changes.len());
}

#[test]
fn unrelated_content_is_not_authoritative() {
    let pair = generate_pair(&PairSpec::clean(71, 0));
    let mut noise = Gray::new(pair.original.w, pair.original.h, 255);
    for i in 0..noise.data.len() {
        let (x, y) = (i % noise.w, i / noise.w);
        if (x * 31 + y * 17) % 211 < 4 || ((x / 53 + y / 29) % 7 == 0 && x % 53 < 2) {
            noise.data[i] = 0;
        }
    }
    let a = page_from_raster(pair.original, "a.png", None);
    let b = page_from_raster(noise, "b.png", None);
    let c = compare_pages(a, b, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
    assert!(!c.result.warnings.is_empty());
    assert_ne!(c.result.registration.quality, RegistrationQuality::Reliable);
}

#[test]
fn cancellation_returns_error_and_no_result() {
    let pair = generate_pair(&PairSpec::clean(81, 2));
    let token = CancelToken::new();
    token.cancel();
    let a = page_from_raster(pair.original, "a.png", None);
    let b = page_from_raster(pair.revised, "b.png", None);
    let r = compare_pages(a, b, &ComparisonSettings::default(), &token, &|_| {});
    assert!(matches!(r, Err(CoreError::Cancelled)));
}

#[test]
fn csv_report_matches_authoritative_records() {
    let (c, _) = run(&PairSpec::clean(91, 5));
    let csv = report::to_csv(&c.result);
    report::validate_csv(&c.result, &csv).unwrap();
    let json = report::to_json(&c.result);
    let back: plandiff_contracts::ComparisonResult = serde_json::from_str(&json).unwrap();
    assert_eq!(back.changes, c.result.changes);
}

#[test]
fn vector_pdf_end_to_end() {
    let pair = generate_pair(&PairSpec::clean(101, 4));
    let dir = std::env::temp_dir().join(format!("plandiff-pdf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pa = dir.join("A-101 rev A.pdf");
    let pb = dir.join("A-101 rev B.pdf");
    std::fs::write(&pa, plandiff_synth::render::to_pdf(&pair.original_scene, plandiff_synth::UNITS_DPI)).unwrap();
    std::fs::write(&pb, plandiff_synth::render::to_pdf(&pair.revised_scene, plandiff_synth::UNITS_DPI)).unwrap();
    let info = plandiff_import::inspect_file(&pa, &Default::default()).unwrap();
    assert_eq!(info.pages[0].content_kind, plandiff_contracts::PageContentKind::Vector);
    let c = compare_files(&pa, 0, &pb, 0, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
    assert!((c.revised.w as i64 - pair.revised.w as i64).abs() <= 1 && (c.revised.h as i64 - pair.revised.h as i64).abs() <= 1);
    for t in &pair.truth {
        assert!(detected(&c, &t.bounds), "missed {}", t.description);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
