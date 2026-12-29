//! Pipeline-level tests for the brief's mandatory scenarios.

use super::*;
use plandiff_contracts::{ChangeCategory, Point, RegistrationQuality, TransformKind};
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

fn write_pdfs(tag: &str, a: &plandiff_synth::scene::Scene, b: &plandiff_synth::scene::Scene, oa: plandiff_synth::render::PdfOptions, ob: plandiff_synth::render::PdfOptions) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("plandiff-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (pa, pb) = (dir.join("a.pdf"), dir.join("b.pdf"));
    std::fs::write(&pa, plandiff_synth::render::to_pdf_with(a, plandiff_synth::UNITS_DPI, oa)).unwrap();
    std::fs::write(&pb, plandiff_synth::render::to_pdf_with(b, plandiff_synth::UNITS_DPI, ob)).unwrap();
    (dir, pa, pb)
}

/// Mandatory scenario 2: the same geometry serialised differently (reversed,
/// split, rectangles as lines) yields no changes in vector or raster analysis.
#[test]
fn equivalent_vector_geometry_has_no_changes() {
    use plandiff_synth::render::PdfOptions;
    let pair = generate_pair(&PairSpec::clean(111, 0));
    let (dir, pa, pb) = write_pdfs("equiv", &pair.original_scene, &pair.original_scene, PdfOptions::default(), PdfOptions { equivalent_rewrite: true, native_text: false });
    let c = compare_files(&pa, 0, &pb, 0, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
    assert!(c.result.analysis.vector, "{:?}", c.result.analysis);
    assert!(c.result.changes.is_empty(), "{:?}", c.result.changes);
    let _ = std::fs::remove_dir_all(dir);
}

/// Mandatory scenario 8: numeric dimension changes keep their exact values.
#[test]
fn native_text_dimension_values_are_preserved() {
    use plandiff_synth::render::PdfOptions;
    // Find a seed whose changes include a dimension edit.
    let pair = (121..200)
        .map(|s| generate_pair(&PairSpec::clean(s, 5)))
        .find(|p| p.truth.iter().any(|t| t.description.starts_with("dimension")))
        .expect("a pair with a dimension edit");
    let o = PdfOptions { native_text: true, equivalent_rewrite: false };
    let (dir, pa, pb) = write_pdfs("text", &pair.original_scene, &pair.revised_scene, o, o);
    let c = compare_files(&pa, 0, &pb, 0, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
    assert!(c.result.analysis.text);
    let t = pair.truth.iter().find(|t| t.description.starts_with("dimension")).unwrap();
    let (old, new) = t.description.trim_start_matches("dimension ").split_once(" -> ").unwrap();
    let rec = c.result.changes.iter().find(|r| r.bounds_revised.intersects(&t.bounds.inflate(6.0))).expect("dimension change reported");
    assert_eq!(rec.category, ChangeCategory::DimensionAnnotationChanged);
    let tc = rec.text.as_ref().unwrap();
    assert_eq!((tc.before.as_deref(), tc.after.as_deref()), (Some(old), Some(new)));
    assert!(rec.evidence_methods.contains(&plandiff_contracts::DetectionMethod::Text));
    for t in &pair.truth {
        assert!(detected(&c, &t.bounds), "missed {}", t.description);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Single-digit edits in stroked text are below raster significance at
/// 150 DPI but are exact in vector geometry.
#[test]
fn vector_geometry_catches_single_digit_stroke_edits() {
    use plandiff_synth::render::PdfOptions;
    // Seed 1006 (dev) contains "dimension 66830 -> 66630", missed by raster alone.
    let pair = generate_pair(&PairSpec::clean(1006, 5));
    let t = pair.truth.iter().find(|t| t.description.starts_with("dimension")).expect("dimension edit").clone();
    let raster_only = {
        let a = page_from_raster(pair.original.clone(), "a.png", Some(150.0));
        let b = page_from_raster(pair.revised.clone(), "b.png", Some(150.0));
        compare_pages(a, b, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap()
    };
    let (dir, pa, pb) = write_pdfs("stroke", &pair.original_scene, &pair.revised_scene, PdfOptions::default(), PdfOptions::default());
    let c = compare_files(&pa, 0, &pb, 0, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
    assert!(!detected(&raster_only, &t.bounds), "fixture no longer exercises the raster limit");
    assert!(detected(&c, &t.bounds), "vector analysis missed {}", t.description);
    let _ = std::fs::remove_dir_all(dir);
}

/// Ignore regions drawn by the reviewer suppress changes inside them in every
/// analysis (rendered image, vector geometry, PDF text) and nowhere else.
#[test]
fn ignore_regions_suppress_changes_in_every_analysis_and_only_there() {
    use plandiff_synth::render::PdfOptions;
    let pair = (121..200)
        .map(|s| generate_pair(&PairSpec::clean(s, 5)))
        .find(|p| p.truth.iter().any(|t| t.description.starts_with("dimension")))
        .expect("a pair with a dimension edit");
    let o = PdfOptions { native_text: true, equivalent_rewrite: false };
    let (dir, pa, pb) = write_pdfs("ignore", &pair.original_scene, &pair.revised_scene, o, o);
    let base = compare_files(&pa, 0, &pb, 0, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
    let target = pair.truth.iter().find(|t| t.description.starts_with("dimension")).unwrap();
    assert!(detected(&base, &target.bounds));
    let region = target.bounds.inflate(10.0);
    let settings = ComparisonSettings { ignore_regions: vec![region], ..Default::default() };
    let c = compare_files(&pa, 0, &pb, 0, &settings, &CancelToken::new(), &|_| {}).unwrap();
    assert!(c.result.coverage.ignored_pixels > 0);
    assert!(c.result.changes.iter().all(|ch| !ch.bounds_revised.intersects(&region)), "{:?}", c.result.changes);
    for t in pair.truth.iter().filter(|t| !t.bounds.inflate(6.0).intersects(&region)) {
        assert!(detected(&c, &t.bounds), "missed {} outside the ignore region", t.description);
    }
    assert_ne!(c.result.comparison_id, base.result.comparison_id, "settings are part of the comparison id");
    let _ = std::fs::remove_dir_all(dir);
}

/// Manual alignment from two control point pairs reproduces the automatic
/// result on a rotated, scaled and shifted revision.
#[test]
fn manual_alignment_from_control_points_matches_automatic_alignment() {
    let spec = PairSpec {
        presentation: Presentation { scale: 1.1, rotation_deg: 1.5, translate: (30.0, -20.0), stroke_scale: 1.0, ..Default::default() },
        ..PairSpec::clean(77, 4)
    };
    let (auto, pair) = run(&spec);
    let t = pair.truth_transform;
    // Two well separated points of the original and where the truth sends them.
    let pts = [Point::new(200.0, 180.0), Point::new(1500.0, 1000.0)];
    let pairs: Vec<(Point, Point)> = pts.iter().map(|&p| (p, t.apply(p))).collect();
    let manual = plandiff_registration::transform_from_control_points(&pairs).unwrap();
    let settings = ComparisonSettings { manual_transform: Some(manual), ..Default::default() };
    let a = page_from_raster(pair.original.clone(), "rev-a.png", Some(150.0));
    let b = page_from_raster(pair.revised.clone(), "rev-b.png", Some(150.0));
    let c = compare_pages(a, b, &settings, &CancelToken::new(), &|_| {}).unwrap();
    assert_eq!(c.result.registration.kind, TransformKind::Manual);
    assert!(c.result.authoritative);
    for tr in &pair.truth {
        assert!(detected(&c, &tr.bounds), "missed {}", tr.description);
    }
    assert_eq!(c.result.changes.len(), auto.result.changes.len());
}

/// Points picked in the viewer (aligned original vs revised) become a manual
/// alignment in original-sheet coordinates; ignore areas are clamped to the
/// sheet; bad input is refused.
#[test]
fn rerun_settings_from_viewer_points_and_areas() {
    let spec = PairSpec {
        presentation: Presentation { scale: 1.05, rotation_deg: -1.0, translate: (12.0, 25.0), stroke_scale: 1.0, ..Default::default() },
        ..PairSpec::clean(78, 3)
    };
    let (auto, _) = run(&spec);
    let r = &auto.result;
    // The reviewer sees a residual offset of (3, -2) px and marks it at two spots.
    let shown = [Point::new(300.0, 250.0), Point::new(1400.0, 950.0)];
    let pairs: Vec<_> = shown.iter().map(|&p| (p, Point::new(p.x + 3.0, p.y - 2.0))).collect();
    let s = rerun_settings(r, None, Some(pairs.clone())).unwrap();
    let t = s.manual_transform.unwrap();
    for (p, q) in &pairs {
        let got = t.apply(r.registration.inverse_transform.apply(*p));
        assert!((got.x - q.x).abs() < 1e-6 && (got.y - q.y).abs() < 1e-6, "{got:?} vs {q:?}");
    }
    // Picking the same spot on both sides keeps the automatic alignment.
    let same: Vec<_> = shown.iter().map(|&p| (p, p)).collect();
    let t = rerun_settings(r, None, Some(same)).unwrap().manual_transform.unwrap();
    let a = r.registration.transform;
    assert!((t.a - a.a).abs() < 1e-9 && (t.b - a.b).abs() < 1e-9 && (t.tx - a.tx).abs() < 1e-6 && (t.ty - a.ty).abs() < 1e-6);
    // Empty list returns to automatic; None keeps.
    let mut prev = r.clone();
    prev.settings.manual_transform = Some(t);
    assert!(rerun_settings(&prev, None, Some(vec![])).unwrap().manual_transform.is_none());
    assert!(rerun_settings(&prev, None, None).unwrap().manual_transform.is_some());
    // Coincident points, implausible scale and non-finite values are refused.
    let p = Point::new(10.0, 10.0);
    assert!(rerun_settings(r, None, Some(vec![(p, p), (p, Point::new(20.0, 20.0))])).is_err());
    assert!(rerun_settings(r, None, Some(vec![(p, p), (Point::new(11.0, 10.0), Point::new(900.0, 10.0))])).is_err());
    assert!(rerun_settings(r, None, Some(vec![(Point::new(f64::NAN, 0.0), p)])).is_err());
    // Areas: reversed corners fixed, clamped to the sheet, slivers and NaN dropped.
    let (w, h) = (r.revised.width_px as f64, r.revised.height_px as f64);
    let s = rerun_settings(
        r,
        Some(vec![
            plandiff_contracts::Rect { x0: 200.0, y0: 90.0, x1: 100.0, y1: 10.0 },
            plandiff_contracts::Rect::new(-50.0, h - 20.0, 40.0, h + 300.0),
            plandiff_contracts::Rect::new(10.0, 10.0, 10.5, 90.0),
            plandiff_contracts::Rect::new(f64::NAN, 0.0, 5.0, 5.0),
            plandiff_contracts::Rect::new(w + 10.0, 0.0, w + 50.0, 50.0),
        ]),
        None,
    )
    .unwrap();
    assert_eq!(s.ignore_regions, vec![plandiff_contracts::Rect::new(100.0, 10.0, 200.0, 90.0), plandiff_contracts::Rect::new(0.0, h - 20.0, 40.0, h)]);
    assert!(rerun_settings(r, Some(vec![plandiff_contracts::Rect::new(0.0, 0.0, 5.0, 5.0); MAX_IGNORE_REGIONS + 1]), None).is_err());
}

/// Comparing two different sheets of a set warns that the sheet numbers differ.
#[test]
fn different_sheet_numbers_are_warned() {
    use plandiff_synth::render::{to_pdf_with, PdfOptions};
    let o = PdfOptions { native_text: true, equivalent_rewrite: false };
    let a = plandiff_synth::generate_scene(31, 1754.0, 1240.0);
    let b = plandiff_synth::generate_scene(32, 1754.0, 1240.0);
    let pa = to_pdf_with(&a, plandiff_synth::UNITS_DPI, o);
    let pb = to_pdf_with(&b, plandiff_synth::UNITS_DPI, o);
    let pa2 = to_pdf_with(&plandiff_synth::apply_changes(&a, 4, 2).0, plandiff_synth::UNITS_DPI, o);
    let run = |x: &[u8], y: &[u8]| {
        compare_bytes(SourceBytes { bytes: x, file_name: "a.pdf", page: 0 }, SourceBytes { bytes: y, file_name: "b.pdf", page: 0 }, &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap()
    };
    let wrong = run(&pa, &pb);
    let ids = (a.elements.iter().find_map(|e| e.text.clone().filter(|t| t.starts_with("A-"))), b.elements.iter().find_map(|e| e.text.clone().filter(|t| t.starts_with("A-"))));
    assert_ne!(ids.0, ids.1, "fixture needs two sheet numbers");
    assert!(wrong.result.warnings.iter().any(|w| w.starts_with("The sheet numbers differ")), "{:?}", wrong.result.warnings);
    let right = run(&pa, &pa2);
    assert!(!right.result.warnings.iter().any(|w| w.starts_with("The sheet numbers differ")), "{:?}", right.result.warnings);
}

/// Low-resolution coloured plans, as found on real web pages: light grey room
/// fills, 72 DPI, JPEG, enlarged to 150 DPI on import, rotated and shifted.
/// Guards the trade-off measured on a real 500 px villa plan (16 to 28 false
/// changes before the fill and low-resolution handling, none after).
#[test]
fn low_resolution_coloured_plans_keep_false_changes_rare() {
    use image::codecs::jpeg::JpegEncoder;
    /// `to_drawing` maps this raster's pixels to the original drawing's pixels,
    /// so the fill covers the same part of the drawing in both revisions.
    fn degrade(g: &Gray, to_drawing: &plandiff_contracts::SimilarityTransform, w0: usize, h0: usize) -> Gray {
        // Light grey fill over the building, keep the ink.
        let mut f = g.clone();
        let (x0, x1, y0, y1) = (w0 as f64 * 0.1, w0 as f64 * 0.7, h0 as f64 * 0.15, h0 as f64 * 0.85);
        for y in 0..f.h {
            for x in 0..f.w {
                let q = to_drawing.apply(Point::new(x as f64, y as f64));
                let p = &mut f.data[y * f.w + x];
                if q.x >= x0 && q.x < x1 && q.y >= y0 && q.y < y1 && *p > 230 {
                    *p = 196;
                }
            }
        }
        // 72 DPI, JPEG quality 80, then enlarged back as the importer does.
        let small = f.resample(72.0 / 150.0);
        let mut jpg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpg, 80).encode(&small.data, small.w as u32, small.h as u32, image::ExtendedColorType::L8).unwrap();
        let back = image::load_from_memory(&jpg).unwrap().to_luma8();
        Gray::from_luma(&back).resample(150.0 / 72.0)
    }
    let page = |g: Gray, name: &str| {
        let mut p = page_from_raster(g, name, Some(150.0));
        p.enlargement = 150.0 / 72.0;
        p
    };
    let (mut false_total, mut found_total, mut truth_total) = (0, 0, 0);
    for (seed, changes, rot, shift) in [(131, 0, 0.6, (7.0, -5.0)), (131, 5, 0.6, (7.0, -5.0)), (132, 5, -0.8, (-4.0, 9.0)), (133, 0, 0.3, (12.0, 3.0)), (134, 6, 1.0, (0.0, 0.0)), (135, 4, -0.4, (5.0, 5.0))] {
        let spec = PairSpec {
            presentation: Presentation { scale: 1.0, rotation_deg: rot, translate: shift, stroke_scale: 1.0, ..Default::default() },
            ..PairSpec::clean(seed, changes)
        };
        let pair = generate_pair(&spec);
        let (w0, h0) = (pair.original.w, pair.original.h);
        let a = degrade(&pair.original, &plandiff_contracts::SimilarityTransform::IDENTITY, w0, h0);
        let b = degrade(&pair.revised, &pair.truth_transform.inverse(), w0, h0);
        let c = compare_pages(page(a, "a.jpg"), page(b, "b.jpg"), &ComparisonSettings::default(), &CancelToken::new(), &|_| {}).unwrap();
        let k = c.result.revised.width_px as f64 / pair.revised.w as f64;
        let truth: Vec<_> = pair.truth.iter().map(|t| plandiff_contracts::Rect::new(t.bounds.x0 * k, t.bounds.y0 * k, t.bounds.x1 * k, t.bounds.y1 * k)).collect();
        let hit = |t: &plandiff_contracts::Rect| c.result.changes.iter().any(|ch| ch.bounds_revised.intersects(&t.inflate(12.0)));
        let false_changes = c.result.changes.iter().filter(|ch| !truth.iter().any(|t| ch.bounds_revised.intersects(&t.inflate(12.0)))).count();
        let missed: Vec<_> = pair.truth.iter().zip(&truth).filter(|(_, t)| !hit(t)).map(|(d, _)| d.description.clone()).collect();
        for ch in c.result.changes.iter().filter(|ch| !truth.iter().any(|t| ch.bounds_revised.intersects(&t.inflate(12.0)))) {
            let b = ch.bounds_revised;
            eprintln!("   false {:?} at {:.0},{:.0} {:.0}x{:.0} sep {:.1} px {}+{}", ch.category, b.x0, b.y0, b.width(), b.height(), ch.measurements.mean_separation_px, ch.measurements.added_pixels, ch.measurements.removed_pixels);
        }
        eprintln!("low-res seed {seed}, {changes} edits: found {} of {}, missed {missed:?}, false {false_changes}", truth.len() - missed.len(), truth.len());
        false_total += false_changes;
        found_total += truth.len() - missed.len();
        truth_total += truth.len();
        assert!(c.result.analysis.notes.iter().any(|n| n.starts_with("A low-resolution image was enlarged 2.1 times")));
    }
    eprintln!("low-res total: found {found_total} of {truth_total}, false {false_total}");
    // Measured 2026-12-29: 5 false changes and 13 of 20 edits found (before the
    // low-resolution handling: 208 false changes, 20 of 20 found). The missed
    // edits are single digits and letters about 5 px tall at 72 DPI.
    assert!(false_total <= 6, "false changes {false_total}");
    assert!(found_total * 100 >= truth_total * 60, "found {found_total} of {truth_total}");
}

/// PDF layers: a moved piece of furniture is reported with all layers on and
/// disappears when the furniture layer is turned off; documents keep their
/// identity; the choice is part of the comparison id and stated in the notes.
#[test]
fn hidden_layers_are_left_out_of_the_comparison() {
    let a = plandiff_import::layers_test_pdf(0.0);
    let b = plandiff_import::layers_test_pdf(40.0);
    let run = |s: &ComparisonSettings| {
        compare_bytes(SourceBytes { bytes: &a, file_name: "a.pdf", page: 0 }, SourceBytes { bytes: &b, file_name: "b.pdf", page: 0 }, s, &CancelToken::new(), &|_| {}).unwrap()
    };
    let all = run(&ComparisonSettings::default());
    assert!(!all.result.changes.is_empty(), "the moved furniture is a change");
    let prev = all.result.clone();
    let s = rerun_settings_with_layers(&prev, None, None, Some(vec![
        plandiff_contracts::LayerChoice { name: " FURNITURE ".into(), visible: false },
        plandiff_contracts::LayerChoice { name: "".into(), visible: false },
    ]))
    .unwrap();
    assert_eq!(s.layers, vec![plandiff_contracts::LayerChoice { name: "FURNITURE".into(), visible: false }]);
    let hidden = run(&s);
    assert!(hidden.result.changes.is_empty(), "{:?}", hidden.result.changes);
    assert_eq!(hidden.result.original.sha256, plandiff_contracts::sha256_hex(&a));
    assert_eq!(hidden.result.revised.sha256, plandiff_contracts::sha256_hex(&b));
    assert_ne!(hidden.result.comparison_id, all.result.comparison_id);
    assert!(hidden.result.analysis.notes.iter().any(|n| n == "PDF layers turned off by the reviewer: FURNITURE."));
    // Default settings serialise without a layers entry (earlier ids unchanged).
    assert!(!serde_json::to_string(&ComparisonSettings::default()).unwrap().contains("layers"));
    // Back to the files' defaults.
    assert!(rerun_settings_with_layers(&hidden.result, None, None, Some(vec![])).unwrap().layers.is_empty());
}
