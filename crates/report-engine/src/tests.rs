//! Report validation tests: every report is read back and checked against the
//! authoritative records, and the validators reject reports that disagree.

use super::*;
use plandiff_contracts::{ComparisonSettings, ReviewComment, ReviewEvent};
use plandiff_core::{compare_bytes, CancelToken, SourceBytes};
use plandiff_synth::render::PdfOptions;
use plandiff_synth::{generate_pair, PairSpec};
use std::sync::OnceLock;

struct Fixture {
    result: ComparisonResult,
    overlay: image::RgbaImage,
}

fn fixture() -> &'static Fixture {
    static F: OnceLock<Fixture> = OnceLock::new();
    F.get_or_init(|| {
        let pair = (121..200)
            .map(|s| generate_pair(&PairSpec::clean(s, 5)))
            .find(|p| p.truth.iter().any(|t| t.description.starts_with("dimension")))
            .expect("a pair with a dimension edit");
        let o = PdfOptions { native_text: true, equivalent_rewrite: false };
        let a = plandiff_synth::render::to_pdf_with(&pair.original_scene, plandiff_synth::UNITS_DPI, o);
        let b = plandiff_synth::render::to_pdf_with(&pair.revised_scene, plandiff_synth::UNITS_DPI, o);
        let c = compare_bytes(
            SourceBytes { bytes: &a, file_name: "A-101 rev A.pdf", page: 0 },
            SourceBytes { bytes: &b, file_name: "A-101 rev B.pdf", page: 0 },
            &ComparisonSettings::default(),
            &CancelToken::new(),
            &|_| {},
        )
        .unwrap();
        let overlay = plandiff_core::raster_diff::render_overlay(&c.layers, &c.revised);
        Fixture { result: reviewed(c.result), overlay }
    })
}

/// Decisions of every kind, comments with non-Latin text and a formula-like string.
fn reviewed(mut r: ComparisonResult) -> ComparisonResult {
    assert!(r.changes.len() >= 4, "fixture needs several changes");
    let steps = [
        (ReviewStatus::Confirmed, "Checked against SK-07; ±5 mm, ⌀12 @ 150"),
        (ReviewStatus::Dismissed, "=SUM(A1:A9) is not a formula here"),
        (ReviewStatus::RequiresClarification, "يرجى التأكد من المقاس"),
    ];
    let mut t = 1_766_966_400_000u64;
    for (c, (to, note)) in r.changes.iter_mut().zip(steps) {
        t += 60_000;
        c.review_history.push(ReviewEvent { author: "R. Haddad".into(), from: c.review_status, to, at_ms: t });
        c.review_status = to;
        c.comments.push(ReviewComment { author: "Lina".into(), text: note.into(), created_at_ms: t + 1000 });
    }
    // A later decision on the first change, for history ordering.
    let first = &mut r.changes[0];
    first.review_history.push(ReviewEvent { author: "Lina".into(), from: ReviewStatus::Confirmed, to: ReviewStatus::Resolved, at_ms: t + 600_000 });
    first.review_status = ReviewStatus::Resolved;
    r
}

fn ctx(include_dismissed: bool) -> ReportContext {
    ReportContext {
        project_name: "Tower A — level 3".into(),
        author: "R. Haddad".into(),
        include_dismissed,
        generated_at_ms: 1_766_970_000_000,
    }
}

#[test]
fn pdf_report_matches_records_with_and_without_sheet_image() {
    let f = fixture();
    for sheet in [None, Some(&f.overlay)] {
        let pdf = to_pdf(&f.result, &ctx(true), sheet);
        assert!(pdf.starts_with(b"%PDF-"));
        validate_pdf(&f.result, &ctx(true), &pdf).unwrap();
        let info = plandiff_import::inspect_bytes(&pdf, "r.pdf", &Default::default()).unwrap();
        assert_eq!(info.pages.len(), if sheet.is_some() { 3 } else { 2 }, "pages");
    }
}

#[test]
fn excel_report_matches_records_exactly() {
    let f = fixture();
    let x = to_xlsx(&f.result, &ctx(true)).unwrap();
    validate_xlsx(&f.result, &ctx(true), &x).unwrap();
}

#[test]
fn leaving_out_dismissed_changes_is_validated_both_ways() {
    let f = fixture();
    let c = ctx(false);
    let listed = report_records(&f.result, &c);
    assert_eq!(listed.len(), f.result.changes.len() - 1);
    // Numbers stay those of the full comparison.
    assert_eq!(listed[1].0, 3);
    let pdf = to_pdf(&f.result, &c, Some(&f.overlay));
    validate_pdf(&f.result, &c, &pdf).unwrap();
    assert!(validate_pdf(&f.result, &ctx(true), &pdf).is_err(), "a report without the dismissed change must not pass as complete");
    let x = to_xlsx(&f.result, &c).unwrap();
    validate_xlsx(&f.result, &c, &x).unwrap();
    assert!(validate_xlsx(&f.result, &ctx(true), &x).is_err());
}

#[test]
fn validators_reject_reports_that_disagree_with_the_records() {
    let f = fixture();
    let c = ctx(true);
    // A report written from a different decision on one change.
    let mut other = f.result.clone();
    other.changes[3].review_status = ReviewStatus::Confirmed;
    let pdf = to_pdf(&other, &c, None);
    // Caught by the page text check (the summary counts differ) before the row check.
    assert!(validate_pdf(&f.result, &c, &pdf).is_err());
    let x = to_xlsx(&other, &c).unwrap();
    assert!(validate_xlsx(&f.result, &c, &x).unwrap_err().contains(&f.result.changes[3].id));
    // A report that lost a change.
    let mut fewer = f.result.clone();
    fewer.changes.pop();
    assert!(validate_pdf(&f.result, &c, &to_pdf(&fewer, &c, None)).is_err());
    assert!(validate_xlsx(&f.result, &c, &to_xlsx(&fewer, &c).unwrap()).is_err());
    // A moved box in Excel.
    let mut moved = f.result.clone();
    moved.changes[0].bounds_revised.x0 += 0.25;
    assert!(validate_xlsx(&f.result, &c, &to_xlsx(&moved, &c).unwrap()).is_err());
    // Garbage.
    assert!(validate_pdf(&f.result, &c, b"%PDF-1.7 nothing").is_err());
    assert!(validate_xlsx(&f.result, &c, b"PK not a workbook").is_err());
}

#[test]
fn excel_keeps_exact_text_and_never_writes_formulas() {
    use calamine::{open_workbook_from_rs, Data, Reader, Xlsx};
    let f = fixture();
    let x = to_xlsx(&f.result, &ctx(true)).unwrap();
    let mut wb: Xlsx<_> = open_workbook_from_rs(std::io::Cursor::new(&x)).unwrap();
    let hist = wb.worksheet_range("Review history").unwrap();
    let comments: Vec<String> =
        hist.rows().filter_map(|r| match r.get(6) { Some(Data::String(s)) => Some(s.clone()), _ => None }).collect();
    assert!(comments.contains(&"يرجى التأكد من المقاس".to_string()), "{comments:?}");
    assert!(comments.contains(&"=SUM(A1:A9) is not a formula here".to_string()));
    for name in wb.sheet_names() {
        let formulas = wb.worksheet_formula(&name).unwrap();
        assert!(formulas.used_cells().all(|(_, _, f)| f.is_empty()), "sheet {name} has formulas");
    }
    // The dimension change keeps its exact before/after strings.
    let changes = wb.worksheet_range("Changes").unwrap();
    let dim = f.result.changes.iter().find(|c| c.text.as_ref().is_some_and(|t| t.numeric)).expect("a numeric text change");
    let row = changes.rows().find(|r| matches!(r.get(1), Some(Data::String(s)) if *s == dim.id)).unwrap();
    let t = dim.text.as_ref().unwrap();
    assert_eq!(row[14], Data::String(t.before.clone().unwrap()));
    assert_eq!(row[15], Data::String(t.after.clone().unwrap()));
}

#[test]
fn arabic_comments_print_shaped_and_read_back() {
    let f = fixture();
    let pdf = to_pdf(&f.result, &ctx(true), None);
    validate_pdf(&f.result, &ctx(true), &pdf).unwrap();
    let pages = crate::pdf::read_pages(&pdf).unwrap();
    let all: String = pages.iter().map(|(t, _)| t.as_str()).collect();
    // Right-to-left text is extracted in visual order: "المقاس" reads back reversed.
    let word: String = "المقاس".chars().rev().collect();
    assert!(all.contains(&word), "Arabic word missing from the extracted text");
    assert!(!all.contains('?'), "no replacement characters");
    // Joined forms are used: the glyphs differ from the isolated letters.
    let shaped = crate::shaping::shape("المقاس", false);
    let isolated: Vec<u16> = "المقاس".chars().map(|c| crate::shaping::shape(&c.to_string(), false).glyphs[0].gid).collect();
    let joined: Vec<u16> = shaped.glyphs.iter().rev().map(|g| g.gid).collect();
    assert_ne!(joined, isolated);
}

#[test]
fn characters_outside_the_font_are_reported_not_hidden() {
    let f = fixture();
    let mut r = f.result.clone();
    r.changes[3].comments.push(ReviewComment { author: "Kenji".into(), text: "確認済み".into(), created_at_ms: 1_766_999_000_000 });
    let pdf = to_pdf(&r, &ctx(true), None);
    validate_pdf(&r, &ctx(true), &pdf).unwrap();
    let texts = crate::pdf::build(&r, &ctx(true), crate::pdf::Sheet::None, false).1;
    assert!(texts.concat().contains("arenotinthereportfont"));
    // The fixture alone (Arabic, Latin, symbols) needs no such note.
    let plain = crate::pdf::build(&f.result, &ctx(true), crate::pdf::Sheet::None, false).1;
    assert!(!plain.concat().contains("arenotinthereportfont"));
}

#[test]
fn many_changes_paginate_and_still_validate() {
    let f = fixture();
    let mut r = f.result.clone();
    let base = r.changes.clone();
    r.changes = (0..240)
        .map(|i| {
            let mut c = base[i % base.len()].clone();
            c.id = format!("chg-{i:016x}");
            c
        })
        .collect();
    let c = ctx(true);
    let pdf = to_pdf(&r, &c, Some(&f.overlay));
    validate_pdf(&r, &c, &pdf).unwrap();
    let pages = plandiff_import::inspect_bytes(&pdf, "r.pdf", &Default::default()).unwrap().pages.len();
    assert!(pages >= 8, "{pages} pages");
    validate_xlsx(&r, &c, &to_xlsx(&r, &c).unwrap()).unwrap();
}

#[test]
fn history_is_chronological_and_complete() {
    let f = fixture();
    let h = review_history(&f.result, &ctx(true));
    let events: usize = f.result.changes.iter().map(|c| c.review_history.len() + c.comments.len()).sum();
    assert_eq!(h.len(), events);
    assert!(h.windows(2).all(|w| w[0].at_ms <= w[1].at_ms));
    let last = h.last().unwrap();
    assert_eq!((last.number, &last.action), (1, &HistoryAction::Status { from: ReviewStatus::Confirmed, to: ReviewStatus::Resolved }));
    // Without dismissed changes, their history is left out too.
    let dismissed = f.result.changes.iter().find(|c| c.review_status == ReviewStatus::Dismissed).unwrap();
    assert!(review_history(&f.result, &ctx(false)).iter().all(|e| e.change_id != dismissed.id));
}

#[test]
fn utc_dates() {
    assert_eq!(format_utc(0), "1970-01-01 00:00 UTC");
    assert_eq!(format_utc(1_766_966_400_000), "2025-12-29 00:00 UTC");
    assert_eq!(format_utc(951_782_400_000 + 3_723_000), "2000-02-29 01:02 UTC");
}

#[test]
fn category_and_status_labels_fit_their_pdf_columns() {
    use plandiff_contracts::ChangeCategory::*;
    let cols = crate::pdf::CHANGE_COLS;
    for cat in [Added, Removed, Modified, MovedCandidate, DimensionAnnotationChanged, TextChanged, SpecificationChanged, PresentationOnly, Unclassified, RequiresReview] {
        assert!(crate::shaping::width(cat.label(), crate::pdf::TABLE_SIZE, false) <= cols[2] - 6.0, "{}", cat.label());
    }
    for s in STATUSES {
        assert!(crate::shaping::width(status_label(s), crate::pdf::TABLE_SIZE, false) <= cols[3] - 6.0, "{}", status_label(s));
    }
    // Ids are 16 hex digits; digits are the widest characters in the font.
    let widest = "chg-0000000000000000";
    assert!(crate::shaping::width(widest, crate::pdf::TABLE_SIZE, false) <= cols[1] - 6.0);
    assert!(crate::shaping::width(widest, crate::pdf::TABLE_SIZE, false) <= crate::pdf::HISTORY_COLS[3] - 6.0);
}

/// Reports say when the reviewer aligned the sheets by hand or left areas out,
/// and still validate against the records.
#[test]
fn reports_state_manual_alignment_and_ignore_areas() {
    let f = fixture();
    let mut r = f.result.clone();
    assert!(reviewer_settings(&r).is_empty());
    r.settings.manual_transform = Some(r.registration.transform);
    r.settings.ignore_regions = vec![plandiff_contracts::Rect::new(100.0, 100.0, 400.0, 260.0), plandiff_contracts::Rect::new(900.0, 50.0, 1000.0, 120.0)];
    r.settings.layers = vec![
        plandiff_contracts::LayerChoice { name: "FURNITURE".into(), visible: false },
        plandiff_contracts::LayerChoice { name: "GRID".into(), visible: false },
        plandiff_contracts::LayerChoice { name: "NOTES".into(), visible: true },
    ];
    let lines = reviewer_settings(&r);
    assert_eq!(lines.len(), 4);
    assert!(lines[1].starts_with("2 areas of the sheet were left out"));
    assert_eq!(lines[2], "PDF layers turned off by the reviewer, so not compared: FURNITURE, GRID.");
    assert_eq!(lines[3], "PDF layers turned on by the reviewer: NOTES.");
    for sheet in [None, Some(&f.overlay)] {
        let pdf = to_pdf(&r, &ctx(true), sheet);
        validate_pdf(&r, &ctx(true), &pdf).unwrap();
        let squash = |s: &str| s.split_whitespace().collect::<String>();
        let all: String = crate::pdf::read_pages(&pdf).unwrap().iter().map(|(t, _)| squash(t)).collect();
        for l in &lines {
            assert!(all.contains(&squash(l)), "missing: {l}");
        }
    }
    let x = to_xlsx(&r, &ctx(true)).unwrap();
    validate_xlsx(&r, &ctx(true), &x).unwrap();
    use calamine::{open_workbook_from_rs, Reader, Xlsx};
    let mut wb: Xlsx<_> = open_workbook_from_rs(std::io::Cursor::new(x)).unwrap();
    let sheet = wb.worksheet_range("Summary").unwrap();
    let cell = |k: &str| sheet.rows().find(|row| row[0].to_string() == k).map(|row| row[1].to_string());
    assert_eq!(cell("Alignment method").as_deref(), Some("Set by the reviewer from picked points"));
    assert_eq!(cell("Ignore areas").as_deref(), Some("2"));
    assert_eq!(cell("PDF layers").as_deref(), Some("FURNITURE off, GRID off, NOTES on"));
}
