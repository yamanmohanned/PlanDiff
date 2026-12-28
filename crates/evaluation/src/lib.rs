//! Evaluation harness. Splits are seed ranges: development seeds are
//! 1..1_000_000, holdout seeds start at 1_000_001. Every variant of a drawing
//! is derived from its own seed, so related variants never cross splits.
//! (Until 2026-12-28 holdout started at 10_001, which overlapped the dev seeds
//! of the last dev scenario; see docs/DECISIONS.md.)

use plandiff_contracts::{ChangeCategory, ChangeRecord, ComparisonSettings, Point, RegistrationQuality, SimilarityTransform};
use plandiff_core::{compare_files, compare_pages, page_from_raster, CancelToken};
use plandiff_image::Gray;
use plandiff_synth::{generate_pair, render, Degradation, PairSpec, Presentation, TruthChange, TruthKind, UNITS_DPI};
use serde::Serialize;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Split {
    Dev,
    Holdout,
}

impl Split {
    pub fn base_seed(self) -> u64 {
        match self {
            Split::Dev => 1,
            Split::Holdout => 1_000_001,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Data {
    Synthetic,
    CleanVectorPdf,
    Degraded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Scenario {
    Identical,
    CleanChanges,
    DpiOnly,
    RotateTranslateOnly,
    LineWeightOnly,
    TransformedChanges,
    QuarterTurnChanges,
    PartialOverlap,
    DegradedScan,
    VectorPdf,
    VectorPdfNativeText,
    VectorEquivalentRewrite,
    Unrelated,
}

impl Scenario {
    pub const ALL: [Scenario; 13] = [
        Scenario::Identical,
        Scenario::CleanChanges,
        Scenario::DpiOnly,
        Scenario::RotateTranslateOnly,
        Scenario::LineWeightOnly,
        Scenario::TransformedChanges,
        Scenario::QuarterTurnChanges,
        Scenario::PartialOverlap,
        Scenario::DegradedScan,
        Scenario::VectorPdf,
        Scenario::VectorPdfNativeText,
        Scenario::VectorEquivalentRewrite,
        Scenario::Unrelated,
    ];
    pub fn data(self) -> Data {
        match self {
            Scenario::VectorPdf | Scenario::VectorPdfNativeText | Scenario::VectorEquivalentRewrite => Data::CleanVectorPdf,
            Scenario::DegradedScan => Data::Degraded,
            _ => Data::Synthetic,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Scenario::Identical => "identical (self-compare)",
            Scenario::CleanChanges => "clean changes",
            Scenario::DpiOnly => "DPI 150 vs 200 only",
            Scenario::RotateTranslateOnly => "rotation + shift only",
            Scenario::LineWeightOnly => "line weight x1.4 only",
            Scenario::TransformedChanges => "changes + rotation/shift/DPI",
            Scenario::QuarterTurnChanges => "changes + 90 deg turn",
            Scenario::PartialOverlap => "changes + 25% crop",
            Scenario::DegradedScan => "changes + simulated scan",
            Scenario::VectorPdf => "changes, vector PDF (stroked text)",
            Scenario::VectorPdfNativeText => "changes, vector PDF (native text)",
            Scenario::VectorEquivalentRewrite => "same geometry, rewritten PDF",
            Scenario::Unrelated => "unrelated content",
        }
    }
    pub fn spec(self, seed: u64) -> PairSpec {
        let mut s = PairSpec::clean(seed, 5);
        let jitter = |k: u64| ((seed.wrapping_mul(2654435761).wrapping_add(k * 97)) % 1000) as f64 / 1000.0;
        let p = Presentation { scale: 1.0, stroke_scale: 1.0, ..Default::default() };
        match self {
            Scenario::Identical
            | Scenario::DpiOnly
            | Scenario::RotateTranslateOnly
            | Scenario::LineWeightOnly
            | Scenario::Unrelated
            | Scenario::VectorEquivalentRewrite => s.changes = 0,
            _ => {}
        }
        s.presentation = match self {
            Scenario::DpiOnly => Presentation { scale: 200.0 / 150.0, ..p },
            Scenario::RotateTranslateOnly => Presentation {
                rotation_deg: (jitter(1) - 0.5) * 5.0,
                translate: ((jitter(2) - 0.5) * 60.0, (jitter(3) - 0.5) * 60.0),
                ..p
            },
            Scenario::LineWeightOnly => Presentation { stroke_scale: 1.4, ..p },
            Scenario::TransformedChanges => Presentation {
                scale: 200.0 / 150.0,
                rotation_deg: (jitter(1) - 0.5) * 4.0,
                translate: ((jitter(2) - 0.5) * 40.0, (jitter(3) - 0.5) * 40.0),
                ..p
            },
            Scenario::QuarterTurnChanges => Presentation { quarter_turn: true, translate: (5.0, -3.0), ..p },
            Scenario::PartialOverlap => Presentation { crop_right: 0.25, ..p },
            Scenario::DegradedScan => Presentation { rotation_deg: (jitter(1) - 0.5) * 2.0, translate: (7.0, -4.0), ..p },
            _ => p,
        };
        if self == Scenario::DegradedScan {
            s.degradation = Degradation { noise_sigma: 7.0, speckle: 0.0005, tint: 0.15, jpeg_quality: Some(70) };
        }
        s
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct PairOutcome {
    pub scenario: Scenario,
    pub seed: u64,
    pub truth: usize,
    pub detected_truth: usize,
    pub predictions: usize,
    pub true_predictions: usize,
    pub moves_truth: usize,
    pub moves_flagged: usize,
    pub localization_errors: Vec<f64>,
    /// Median / max registration error against the exact transform (revised px).
    pub registration_error_median: f64,
    pub registration_error_max: f64,
    pub reported_residual_median: f64,
    pub quality: RegistrationQuality,
    pub authoritative: bool,
    pub has_warning: bool,
    pub runtime_ms: f64,
    /// Text truth changes and how many were reported with the exact new text.
    pub text_truth: usize,
    pub text_exact: usize,
    pub vector_ran: bool,
    pub text_ran: bool,
}

/// A text truth change counts as exact when a record at its location carries
/// every word of the new text in `text.after`.
pub fn exact_text(pred: &[ChangeRecord], truth: &[TruthChange], slack: f64) -> (usize, usize) {
    let mut n = 0;
    let mut ok = 0;
    for t in truth.iter().filter(|t| t.kind == TruthKind::TextChanged) {
        n += 1;
        let Some((_, new)) = t.description.split_once(" -> ") else { continue };
        let tb = t.bounds.inflate(slack);
        if pred.iter().any(|p| {
            p.bounds_revised.intersects(&tb)
                && p.text.as_ref().and_then(|x| x.after.as_ref()).is_some_and(|after| new.split_whitespace().all(|w| after.contains(w)))
        }) {
            ok += 1;
        }
    }
    (n, ok)
}

pub fn match_changes(pred: &[ChangeRecord], truth: &[TruthChange], slack: f64) -> (usize, usize, Vec<f64>, usize) {
    let mut detected = 0;
    let mut loc = Vec::new();
    let mut moves_flagged = 0;
    for t in truth {
        let tb = t.bounds.inflate(slack);
        let hits: Vec<&ChangeRecord> = pred.iter().filter(|p| p.bounds_revised.intersects(&tb)).collect();
        if !hits.is_empty() {
            detected += 1;
            let c = t.bounds.center();
            loc.push(hits.iter().map(|h| h.bounds_revised.center().distance(&c)).fold(f64::INFINITY, f64::min));
            if t.kind == TruthKind::Moved && hits.iter().any(|h| h.category == ChangeCategory::MovedCandidate) {
                moves_flagged += 1;
            }
        }
    }
    let true_pred = pred.iter().filter(|p| truth.iter().any(|t| p.bounds_revised.intersects(&t.bounds.inflate(slack)))).count();
    (detected, true_pred, loc, moves_flagged)
}

fn registration_error(est: &SimilarityTransform, truth: &SimilarityTransform, w: usize, h: usize) -> (f64, f64) {
    let mut e = Vec::new();
    for j in 1..10 {
        for i in 1..10 {
            let p = Point::new(w as f64 * i as f64 / 10.0, h as f64 * j as f64 / 10.0);
            e.push(est.apply(p).distance(&truth.apply(p)));
        }
    }
    e.sort_by(f64::total_cmp);
    (e[e.len() / 2], *e.last().unwrap())
}

fn unrelated_raster(w: usize, h: usize, seed: u64) -> Gray {
    let mut g = Gray::new(w, h, 255);
    let k = (seed % 13 + 17) as usize;
    for i in 0..g.data.len() {
        let (x, y) = (i % w, i / w);
        if (x * k + y * 31) % 211 < 3 || ((x / 53 + y / (k + 10)) % 7 == 0 && x % 53 < 2) {
            g.data[i] = 0;
        }
    }
    g
}

pub fn run_pair(scenario: Scenario, seed: u64, settings: &ComparisonSettings) -> PairOutcome {
    let spec = scenario.spec(seed);
    let pair = generate_pair(&spec);
    let cancel = CancelToken::new();
    let start = Instant::now();
    let (comparison, truth, truth_t) = match scenario {
        Scenario::Identical => {
            let a = page_from_raster(pair.original.clone(), "a.png", Some(150.0));
            let b = page_from_raster(pair.original.clone(), "a.png", Some(150.0));
            (compare_pages(a, b, settings, &cancel, &|_| {}).unwrap(), vec![], SimilarityTransform::IDENTITY)
        }
        Scenario::Unrelated => {
            let a = page_from_raster(pair.original.clone(), "a.png", None);
            let b = page_from_raster(unrelated_raster(pair.original.w, pair.original.h, seed), "b.png", None);
            (compare_pages(a, b, settings, &cancel, &|_| {}).unwrap(), vec![], SimilarityTransform::IDENTITY)
        }
        Scenario::VectorPdf | Scenario::VectorPdfNativeText | Scenario::VectorEquivalentRewrite => {
            let dir = std::env::temp_dir().join(format!("plandiff-eval-{}-{seed}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let (pa, pb) = (dir.join("a.pdf"), dir.join("b.pdf"));
            let native_text = scenario == Scenario::VectorPdfNativeText;
            let opts = render::PdfOptions { native_text, equivalent_rewrite: false };
            std::fs::write(&pa, render::to_pdf_with(&pair.original_scene, UNITS_DPI, opts)).unwrap();
            if scenario == Scenario::VectorEquivalentRewrite {
                let rw = render::PdfOptions { native_text: false, equivalent_rewrite: true };
                std::fs::write(&pb, render::to_pdf_with(&pair.original_scene, UNITS_DPI, rw)).unwrap();
            } else {
                std::fs::write(&pb, render::to_pdf_with(&pair.revised_scene, UNITS_DPI, opts)).unwrap();
            }
            let c = compare_files(&pa, 0, &pb, 0, settings, &cancel, &|_| {}).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            if scenario == Scenario::VectorEquivalentRewrite {
                (c, vec![], SimilarityTransform::IDENTITY)
            } else {
                (c, pair.truth.clone(), pair.truth_transform)
            }
        }
        _ => {
            let a = page_from_raster(pair.original.clone(), "a.png", Some(150.0));
            let b = page_from_raster(pair.revised.clone(), "b.png", None);
            (compare_pages(a, b, settings, &cancel, &|_| {}).unwrap(), pair.truth.clone(), pair.truth_transform)
        }
    };
    let runtime_ms = start.elapsed().as_secs_f64() * 1000.0;
    let r = &comparison.result;
    let (detected, true_pred, loc, moves_flagged) = match_changes(&r.changes, &truth, 6.0);
    let (text_truth, text_exact) = exact_text(&r.changes, &truth, 6.0);
    let (reg_med, reg_max) = if scenario == Scenario::Unrelated {
        (f64::NAN, f64::NAN)
    } else {
        registration_error(&r.registration.transform, &truth_t, pair.original.w, pair.original.h)
    };
    PairOutcome {
        scenario,
        seed,
        truth: truth.len(),
        detected_truth: detected,
        predictions: r.changes.len(),
        true_predictions: true_pred,
        moves_truth: truth.iter().filter(|t| t.kind == TruthKind::Moved).count(),
        moves_flagged,
        localization_errors: loc,
        registration_error_median: reg_med,
        registration_error_max: reg_max,
        reported_residual_median: r.registration.median_residual_px,
        quality: r.registration.quality,
        authoritative: r.authoritative,
        has_warning: !r.warnings.is_empty(),
        runtime_ms,
        text_truth,
        text_exact,
        vector_ran: r.analysis.vector,
        text_ran: r.analysis.text,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub scenario: Scenario,
    pub name: String,
    pub data: Data,
    pub pairs: usize,
    pub truth: usize,
    pub predictions: usize,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
    pub false_positives: usize,
    pub moves_flagged: String,
    pub exact_text: String,
    pub median_localization_px: f64,
    pub median_registration_error_px: f64,
    pub max_registration_error_px: f64,
    pub reliable_fraction: f64,
    pub flagged_fraction: f64,
    pub mean_runtime_ms: f64,
}

fn median(mut v: Vec<f64>) -> f64 {
    v.retain(|x| x.is_finite());
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

pub fn summarize(outcomes: &[PairOutcome]) -> Vec<Summary> {
    Scenario::ALL
        .iter()
        .filter_map(|&s| {
            let o: Vec<&PairOutcome> = outcomes.iter().filter(|o| o.scenario == s).collect();
            if o.is_empty() {
                return None;
            }
            let truth: usize = o.iter().map(|x| x.truth).sum();
            let det: usize = o.iter().map(|x| x.detected_truth).sum();
            let pred: usize = o.iter().map(|x| x.predictions).sum();
            let tp: usize = o.iter().map(|x| x.true_predictions).sum();
            let precision = if pred == 0 { 1.0 } else { tp as f64 / pred as f64 };
            let recall = if truth == 0 { f64::NAN } else { det as f64 / truth as f64 };
            let f1 = if recall.is_nan() { f64::NAN } else { 2.0 * precision * recall / (precision + recall).max(1e-9) };
            let mt: usize = o.iter().map(|x| x.moves_truth).sum();
            let mf: usize = o.iter().map(|x| x.moves_flagged).sum();
            Some(Summary {
                scenario: s,
                name: s.name().into(),
                data: s.data(),
                pairs: o.len(),
                truth,
                predictions: pred,
                precision,
                recall,
                f1,
                false_positives: pred - tp,
                moves_flagged: if mt == 0 { "-".into() } else { format!("{mf}/{mt}") },
                exact_text: {
                    let tt: usize = o.iter().map(|x| x.text_truth).sum();
                    let te: usize = o.iter().map(|x| x.text_exact).sum();
                    if o.iter().any(|x| x.text_ran) && tt > 0 { format!("{te}/{tt}") } else { "-".into() }
                },
                median_localization_px: median(o.iter().flat_map(|x| x.localization_errors.clone()).collect()),
                median_registration_error_px: median(o.iter().map(|x| x.registration_error_median).collect()),
                max_registration_error_px: o.iter().map(|x| x.registration_error_max).filter(|v| v.is_finite()).fold(f64::NAN, f64::max),
                reliable_fraction: o.iter().filter(|x| x.quality == RegistrationQuality::Reliable).count() as f64 / o.len() as f64,
                flagged_fraction: o.iter().filter(|x| x.quality != RegistrationQuality::Reliable || !x.authoritative || x.has_warning).count() as f64 / o.len() as f64,
                mean_runtime_ms: o.iter().map(|x| x.runtime_ms).sum::<f64>() / o.len() as f64,
            })
        })
        .collect()
}

pub fn run_suite(split: Split, pairs_per_scenario: usize, threads: usize, settings: &ComparisonSettings) -> Vec<PairOutcome> {
    run_suite_filtered(split, pairs_per_scenario, threads, settings, None)
}

pub fn run_suite_filtered(split: Split, pairs_per_scenario: usize, threads: usize, settings: &ComparisonSettings, only: Option<&str>) -> Vec<PairOutcome> {
    let mut jobs = Vec::new();
    for (si, s) in Scenario::ALL.iter().enumerate() {
        if only.is_some_and(|o| !s.name().contains(o)) {
            continue;
        }
        for k in 0..pairs_per_scenario {
            // Each (scenario, k) gets its own drawing seed inside the split's range.
            jobs.push((*s, split.base_seed() + (si * 1000 + k) as u64));
        }
    }
    let jobs = std::sync::Mutex::new(jobs);
    let out = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|sc| {
        for _ in 0..threads.max(1) {
            sc.spawn(|| loop {
                let job = jobs.lock().unwrap().pop();
                let Some((s, seed)) = job else { break };
                let r = run_pair(s, seed, settings);
                out.lock().unwrap().push(r);
            });
        }
    });
    let mut v = out.into_inner().unwrap();
    v.sort_by_key(|o| (o.scenario as u32, o.seed));
    v
}

fn f(v: f64, d: usize) -> String {
    if v.is_nan() { "n/a".into() } else { format!("{v:.d$}") }
}

pub fn markdown(summaries: &[Summary]) -> String {
    let mut s = String::from("| Scenario | Data | Pairs | Truth | Pred | Precision | Recall | F1 | FP | Moves flagged | Exact text | Median loc. err (px) | Median reg. err (px) | Max reg. err (px) | Reliable | Flagged | Mean time (ms) |\n|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|\n");
    for x in summaries {
        s.push_str(&format!(
            "| {} | {:?} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {:.0}% | {:.0}% | {:.0} |\n",
            x.name,
            x.data,
            x.pairs,
            x.truth,
            x.predictions,
            f(x.precision * 100.0, 1) + "%",
            if x.recall.is_nan() { "n/a".into() } else { f(x.recall * 100.0, 1) + "%" },
            if x.f1.is_nan() { "n/a".into() } else { f(x.f1 * 100.0, 1) + "%" },
            x.false_positives,
            x.moves_flagged,
            x.exact_text,
            f(x.median_localization_px, 1),
            f(x.median_registration_error_px, 2),
            f(x.max_registration_error_px, 2),
            x.reliable_fraction * 100.0,
            x.flagged_fraction * 100.0,
            x.mean_runtime_ms
        ));
    }
    s
}
