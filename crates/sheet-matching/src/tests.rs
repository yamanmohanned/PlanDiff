//! Scenario 11: reordered drawing sets are matched or flagged.

use super::*;
use plandiff_synth::render::{to_pdf_set, PdfOptions};
use plandiff_synth::{apply_changes, generate_scene, scene::Scene, UNITS_DPI};

const W: f32 = 1754.0;
const H: f32 = 1240.0;

fn fp(pdf: &[u8]) -> Vec<SheetFingerprint> {
    fingerprint_document(pdf, "set.pdf", &ImportLimits::default(), &|| false, &|_, _| {}).unwrap()
}

fn sets(seed: u64, n: usize, drop: usize, native_text: bool) -> (Vec<u8>, Vec<u8>, Vec<(u32, u32)>, u32, u32) {
    let p = plandiff_synth::generate_set_pair(seed, n, drop, native_text);
    (p.original_pdf, p.revised_pdf, p.pairs, p.dropped_original, p.added_revised)
}

fn check(m: &SetMatch, truth: &[(u32, u32)], dropped: u32, new_page: u32) {
    let mut got: Vec<(u32, u32)> = m.pairs.iter().map(|p| (p.original_page, p.revised_page)).collect();
    got.sort();
    let mut want = truth.to_vec();
    want.sort();
    assert_eq!(got, want, "pairs\n{m:#?}");
    assert_eq!(m.unmatched_original, vec![dropped]);
    assert_eq!(m.unmatched_revised, vec![new_page]);
}

#[test]
fn reordered_set_with_sheet_numbers_is_matched() {
    let (a, b, truth, dropped, new_page) = sets(501, 8, 3, true);
    let (fa, fb) = (fp(&a), fp(&b));
    assert!(fa.iter().all(|s| s.sheet_id.as_deref().is_some_and(|id| id.starts_with("A-"))), "{:?}", fa.iter().map(|s| &s.sheet_id).collect::<Vec<_>>());
    let m = match_sets(&fa, &fb);
    check(&m, &truth, dropped, new_page);
    // Unique sheet numbers decide clearly; nothing needs review.
    let unique = fa.iter().filter_map(|s| s.sheet_id.clone()).collect::<HashSet<_>>().len() == fa.len();
    if unique {
        assert!(m.pairs.iter().all(|p| !p.needs_review), "{m:#?}");
        assert!(m.pairs.iter().all(|p| p.reasons[0].starts_with("same sheet number")));
    }
}

#[test]
fn reordered_set_without_text_is_matched_by_appearance() {
    // Outlined text: no sheet numbers, no words; appearance alone must decide.
    let (a, b, truth, dropped, new_page) = sets(601, 8, 5, false);
    let (fa, fb) = (fp(&a), fp(&b));
    assert!(fa.iter().chain(&fb).all(|s| s.sheet_id.is_none() && s.word_count == 0));
    let m = match_sets(&fa, &fb);
    check(&m, &truth, dropped, new_page);
    assert!(m.notes.iter().any(|n| n.contains("No sheet numbers were found in the original set")));
}

#[test]
fn duplicate_sheet_numbers_are_reported() {
    // The same sheet twice in one set (for example a superseded copy left in).
    let s = generate_scene(701, W, H);
    let o = PdfOptions { native_text: true, equivalent_rewrite: false };
    let a = to_pdf_set(&[s.clone(), generate_scene(702, W, H)], UNITS_DPI, o);
    let b = to_pdf_set(&[s.clone(), apply_changes(&s, 9, 2).0], UNITS_DPI, o);
    let m = match_sets(&fp(&a), &fp(&b));
    assert!(m.notes.iter().any(|n| n.starts_with("The revised set uses the same sheet number on more than one page")), "{:?}", m.notes);
    // The original sheet pairs with one copy; the other copy is contested or unmatched, never silently paired with sheet 702.
    let with_702: Vec<_> = m.pairs.iter().filter(|p| p.original_page == 1).collect();
    assert!(with_702.iter().all(|p| p.needs_review), "{m:#?}");
}

#[test]
fn unrelated_sets_are_not_paired() {
    let o = PdfOptions { native_text: false, equivalent_rewrite: false };
    let a = to_pdf_set(&(0..4).map(|i| generate_scene(801 + i, W, H)).collect::<Vec<_>>(), UNITS_DPI, o);
    let b = to_pdf_set(&(0..4).map(|i| generate_scene(901 + i, W, H)).collect::<Vec<_>>(), UNITS_DPI, o);
    let m = match_sets(&fp(&a), &fp(&b));
    assert!(m.pairs.iter().all(|p| p.needs_review), "{m:#?}");
}

#[test]
fn sheet_number_shapes() {
    for ok in ["A-101", "A101", "S2.01", "M-3.2", "FP_12", "E1"] {
        assert!(looks_like_sheet_number(ok), "{ok}");
    }
    for bad in ["A", "6830", "BED1A", "REV", "1-100", "ABCD-1", "A-12345", "A-1.", "A--1", ""] {
        assert!(!looks_like_sheet_number(bad), "{bad}");
    }
}

#[test]
fn single_pages_and_images_fingerprint() {
    let s = generate_scene(1001, W, H);
    let png = {
        let g = plandiff_synth::render::rasterize(&s, &plandiff_contracts::SimilarityTransform::IDENTITY, W as u32, H as u32, 1.0);
        let img = image::GrayImage::from_raw(g.w as u32, g.h as u32, g.data).unwrap();
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    let f = fingerprint_document(&png, "a.png", &ImportLimits::default(), &|| false, &|_, _| {}).unwrap();
    assert_eq!(f.len(), 1);
    assert!(f[0].sheet_id.is_none());
    let pdf = to_pdf_set(&[s], UNITS_DPI, PdfOptions { native_text: true, equivalent_rewrite: false });
    let m = match_sets(&f, &fp(&pdf));
    assert_eq!(m.pairs.len(), 1, "an image of a sheet matches its PDF");
    assert!(matches!(fingerprint_document(&pdf, "x.pdf", &ImportLimits::default(), &|| true, &|_, _| {}), Err(SheetError::Cancelled)));
}

/// Give a scene a chosen sheet number (stroke text and native text).
fn with_sheet_number(s: &Scene, id: &str) -> Scene {
    use plandiff_synth::scene::{text_prims, ElementKind, Prim};
    let mut s = s.clone();
    for el in &mut s.elements {
        if el.kind == ElementKind::TitleText && el.text.as_deref().is_some_and(|t| t.starts_with("A-")) {
            let (x, y) = el
                .prims
                .iter()
                .filter_map(|p| if let Prim::Line { x0, y0, x1, y1, .. } = *p { Some((x0.min(x1), y0.min(y1))) } else { None })
                .fold((f32::MAX, f32::MAX), |a, b| (a.0.min(b.0), a.1.min(b.1)));
            el.prims = text_prims(id, x, y, 22.0, 2.0);
            el.text = Some(id.to_string());
        }
    }
    s
}

/// Typical floors: the same drawing on several sheets. Native sheet numbers
/// decide; without native text the outlined sheet numbers are what differs
/// between the sheets, and the appearance score (with the shared drawing
/// removed) still tells them apart.
#[test]
fn identical_typical_floors_are_decided_by_sheet_number_or_flagged() {
    let base = generate_scene(1101, W, H);
    let ids = ["A-103", "A-104", "A-105"];
    let originals: Vec<Scene> = ids.iter().map(|id| with_sheet_number(&base, id)).collect();
    // Revised: order changed, one floor revised.
    let order = [2usize, 0, 1];
    let revised: Vec<Scene> = order
        .iter()
        .map(|&i| if i == 0 { apply_changes(&originals[0], 5, 2).0 } else { originals[i].clone() })
        .collect();
    for text in [true, false] {
        let o = PdfOptions { native_text: text, equivalent_rewrite: false };
        let m = match_sets(&fp(&to_pdf_set(&originals, UNITS_DPI, o)), &fp(&to_pdf_set(&revised, UNITS_DPI, o)));
        let mut got: Vec<(u32, u32)> = m.pairs.iter().map(|p| (p.original_page, p.revised_page)).collect();
        got.sort();
        assert_eq!(got, vec![(0, 1), (1, 2), (2, 0)], "text {text}: {m:#?}");
        if text {
            assert!(m.pairs.iter().all(|p| !p.needs_review), "{m:#?}");
        }
    }
    // Truly identical sheets (same number too) cannot be told apart: flagged, not guessed.
    let same = with_sheet_number(&base, "A-103");
    let o = PdfOptions { native_text: false, equivalent_rewrite: false };
    let m = match_sets(&fp(&to_pdf_set(&[same.clone(), same.clone()], UNITS_DPI, o)), &fp(&to_pdf_set(&[same.clone(), same], UNITS_DPI, o)));
    assert!(m.pairs.iter().all(|p| p.needs_review), "{m:#?}");
}

/// A revised set exported at another resolution and shifted on the page still matches.
#[test]
fn rescaled_and_shifted_sheets_still_match() {
    let o = PdfOptions { native_text: false, equivalent_rewrite: false };
    let originals: Vec<Scene> = (0..5).map(|i| generate_scene(1201 + i, W, H)).collect();
    let revised: Vec<Scene> = originals
        .iter()
        .rev()
        .map(|s| Scene { elements: s.elements.iter().map(|e| e.translated(25.0, -18.0)).collect(), ..s.clone() })
        .collect();
    let a = to_pdf_set(&originals, UNITS_DPI, o);
    let b = to_pdf_set(&revised, UNITS_DPI * 0.8, o); // larger paper, same drawing
    let m = match_sets(&fp(&a), &fp(&b));
    let mut got: Vec<(u32, u32)> = m.pairs.iter().map(|p| (p.original_page, p.revised_page)).collect();
    got.sort();
    assert_eq!(got, (0..5).map(|i| (i, 4 - i)).collect::<Vec<_>>(), "{m:#?}");
}

/// Benchmark: many random sets (seeds 1,000,001+, not used by the tests above).
/// Run with `cargo test --release -p plandiff-sheets benchmark -- --ignored --nocapture`.
#[test]
#[ignore]
fn benchmark_random_sets() {
    for text in [true, false] {
        let (mut pairs_ok, mut pairs_total, mut wrong, mut missed, mut review, mut unmatched_ok, mut unmatched_total) = (0, 0, 0, 0, 0, 0, 0);
        let t0 = std::time::Instant::now();
        let mut pages = 0;
        for k in 0..20u64 {
            let seed = 1_000_001 + k * 100;
            let (a, b, truth, dropped, new_page) = sets(seed, 10, (k % 10) as usize, text);
            let (fa, fb) = (fp(&a), fp(&b));
            pages += fa.len() + fb.len();
            let m = match_sets(&fa, &fb);
            for &(i, j) in &truth {
                pairs_total += 1;
                match m.pairs.iter().find(|p| p.original_page == i) {
                    Some(p) if p.revised_page == j => pairs_ok += 1,
                    Some(_) => wrong += 1,
                    None => missed += 1,
                }
            }
            for p in &m.pairs {
                if !truth.contains(&(p.original_page, p.revised_page)) && p.original_page == dropped {
                    wrong += 1;
                }
            }
            review += m.pairs.iter().filter(|p| p.needs_review).count();
            unmatched_total += 2;
            unmatched_ok += m.unmatched_original.contains(&dropped) as usize + m.unmatched_revised.contains(&new_page) as usize;
        }
        println!(
            "native text {text}: {pairs_ok}/{pairs_total} pairs right, {wrong} wrong, {missed} missed, {review} marked for review, {unmatched_ok}/{unmatched_total} removed/added sheets left unmatched; {pages} pages in {:.2} s",
            t0.elapsed().as_secs_f64()
        );
    }
}
