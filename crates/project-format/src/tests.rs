//! Project persistence tests: round trips, atomic save under injected
//! failures, corruption detection, backup recovery and version handling
//! (brief scenarios 13 and 14).

use super::*;
use plandiff_contracts::{ComparisonSettings, ReviewComment, ReviewEvent, ReviewStatus};
use plandiff_core::{compare_bytes, CancelToken, CoreError, SourceBytes};
use plandiff_synth::render::PdfOptions;
use plandiff_synth::{generate_pair, PairSpec};
use std::sync::OnceLock;

struct Fixture {
    a: Vec<u8>,
    b: Vec<u8>,
    result: ComparisonResult,
}

/// One real vector-PDF comparison with a dimension edit, shared by all tests.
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
        assert!(c.result.changes.len() >= 3, "fixture needs several changes");
        Fixture { a, b, result: c.result }
    })
}

/// A project with review decisions of every kind applied.
fn reviewed_project() -> Project {
    let f = fixture();
    let mut p = Project::new("Tower A — level 3");
    p.report.author = "R. Haddad".into();
    p.report.include_dismissed = false;
    p.add_source(EmbeddedSource::new("A-101 rev A.pdf", f.a.clone()));
    p.add_source(EmbeddedSource::new("A-101 rev B.pdf", f.b.clone()));
    let mut r = f.result.clone();
    let decisions = [ReviewStatus::Confirmed, ReviewStatus::Dismissed, ReviewStatus::RequiresClarification];
    for (c, to) in r.changes.iter_mut().zip(decisions) {
        c.review_history.push(ReviewEvent { author: "R. Haddad".into(), from: c.review_status, to, at_ms: 1_766_000_000_123 });
        c.review_status = to;
        c.comments.push(ReviewComment {
            author: "R. Haddad".into(),
            text: "Checked against the structural set; \"see SK-07\", ±5 mm, ⌀12 @ 150".into(),
            created_at_ms: 1_766_000_000_456,
        });
    }
    p.upsert_comparison(r);
    p
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("plandiff-project-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn same_content(a: &Project, b: &Project) {
    assert_eq!(a.sources, b.sources);
    assert_eq!(a.comparisons, b.comparisons);
    assert_eq!(a.report, b.report);
    assert_eq!(a.meta.project_id, b.meta.project_id);
    assert_eq!(a.meta.name, b.meta.name);
    assert_eq!(a.meta.created_at_ms, b.meta.created_at_ms);
}

fn leftovers(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".saving-"))
        .collect()
}

fn exec(path: &Path, sql: &str) {
    let c = Connection::open(path).unwrap();
    c.execute_batch(sql).unwrap();
}

#[test]
fn round_trip_preserves_geometry_settings_and_review_decisions() {
    let dir = temp_dir("roundtrip");
    let path = dir.join("tower.plandiff");
    let p = reviewed_project();
    save(&p, &path).unwrap();
    let (back, rep) = open(&path).unwrap();
    same_content(&p, &back);
    assert!(!rep.upgraded && !rep.recovered_from_backup && rep.notes.is_empty(), "{rep:?}");
    // Spot-check what the brief lists explicitly.
    let (x, y) = (&p.comparisons[0], &back.comparisons[0]);
    assert_eq!(x.registration.transform, y.registration.transform);
    assert_eq!(x.settings, y.settings);
    for (c, d) in x.changes.iter().zip(&y.changes) {
        assert_eq!(c.bounds_revised, d.bounds_revised);
        assert_eq!(c.bounds_original, d.bounds_original);
        assert_eq!(c.review_status, d.review_status);
        assert_eq!(c.review_history, d.review_history);
        assert_eq!(c.comments, d.comments);
        assert_eq!(c.text, d.text);
    }
    assert_eq!(back.meta.saved_with_engine, ENGINE_VERSION);
    // Saving the reopened project again changes nothing but timestamps.
    save(&back, &path).unwrap();
    same_content(&p, &open(&path).unwrap().0);
    assert!(leftovers(&dir).is_empty());
    let _ = fs::remove_dir_all(dir);
}

/// Scenario 13: review decisions survive reopening, and the evidence rebuilt
/// from the embedded documents matches the saved records exactly.
#[test]
fn reopened_project_rebuilds_the_same_evidence_from_embedded_documents() {
    let dir = temp_dir("reopen");
    let path = dir.join("p.plandiff");
    let p = reviewed_project();
    save(&p, &path).unwrap();
    let (back, _) = open(&path).unwrap();
    let r = &back.comparisons[0];
    let a = back.source(&r.original.sha256).unwrap();
    let b = back.source(&r.revised.sha256).unwrap();
    let again = compare_bytes(
        SourceBytes { bytes: &a.bytes, file_name: &r.original.file_name, page: r.original.page_index },
        SourceBytes { bytes: &b.bytes, file_name: &r.revised.file_name, page: r.revised.page_index },
        &r.settings,
        &CancelToken::new(),
        &|_| {},
    )
    .unwrap();
    assert_eq!(again.result.comparison_id, r.comparison_id);
    assert_eq!(again.result.registration.transform, r.registration.transform);
    let key = |c: &plandiff_contracts::ChangeRecord| (c.id.clone(), c.category, c.bounds_revised);
    assert_eq!(again.result.changes.iter().map(key).collect::<Vec<_>>(), r.changes.iter().map(key).collect::<Vec<_>>());
    // The decisions come from the file, not from the recomputation.
    assert_eq!(r.changes[0].review_status, ReviewStatus::Confirmed);
    assert_eq!(r.changes[1].review_status, ReviewStatus::Dismissed);
    assert_eq!(r.changes[2].review_status, ReviewStatus::RequiresClarification);
    let _ = fs::remove_dir_all(dir);
}

/// A save that fails at any step leaves the previous file exactly as it was
/// and leaves no temporary files behind.
#[test]
fn failed_save_at_any_step_keeps_the_previous_file() {
    let dir = temp_dir("atomic");
    let path = dir.join("p.plandiff");
    let first = reviewed_project();
    save(&first, &path).unwrap();
    let before = fs::read(&path).unwrap();
    let mut second = first.clone();
    second.comparisons[0].changes[0].review_status = ReviewStatus::Resolved;
    second.meta.name = "renamed".into();
    for step in [SaveStep::Written, SaveStep::Verified, SaveStep::BeforeReplace] {
        let err = save_with_hook(&second, &path, &|s| {
            if s == step { Err(io::Error::other("simulated power loss")) } else { Ok(()) }
        })
        .unwrap_err();
        assert!(err.to_string().contains("simulated"), "{err}");
        assert_eq!(fs::read(&path).unwrap(), before, "target changed after failure at {step:?}");
        same_content(&first, &open_file(&path).unwrap().0);
        assert!(leftovers(&dir).is_empty(), "temp files left after {step:?}: {:?}", leftovers(&dir));
    }
    // A save into a directory that does not exist fails without side effects.
    assert!(save(&second, &dir.join("missing").join("p.plandiff")).is_err());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn each_save_keeps_the_previous_version_as_backup() {
    let dir = temp_dir("backup");
    let path = dir.join("p.plandiff");
    let first = reviewed_project();
    save(&first, &path).unwrap();
    assert!(!backup_path(&path).exists(), "no backup before a second save");
    let mut second = first.clone();
    second.comparisons[0].changes[0].review_status = ReviewStatus::Resolved;
    save(&second, &path).unwrap();
    same_content(&second, &open_file(&path).unwrap().0);
    same_content(&first, &open_file(&backup_path(&path)).unwrap().0);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn tampered_embedded_document_is_detected_and_backup_is_offered() {
    let dir = temp_dir("tamper-src");
    let path = dir.join("p.plandiff");
    let first = reviewed_project();
    save(&first, &path).unwrap();
    save(&first, &path).unwrap(); // creates the backup
    {
        // Flip one byte inside the first embedded PDF.
        let c = Connection::open(&path).unwrap();
        let mut bytes: Vec<u8> = c.query_row("SELECT bytes FROM sources WHERE rowid = 1", [], |r| r.get(0)).unwrap();
        let i = bytes.len() / 2;
        bytes[i] ^= 0x20;
        c.execute("UPDATE sources SET bytes = ?1 WHERE rowid = 1", params![bytes]).unwrap();
    }
    match open_file(&path) {
        Err(ProjectError::Corrupt(m)) => assert!(m.contains("checksum"), "{m}"),
        other => panic!("expected corruption, got {other:?}"),
    }
    let (p, rep) = open(&path).unwrap();
    assert!(rep.recovered_from_backup && rep.notes[0].contains("backup"), "{rep:?}");
    same_content(&first, &p);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn tampered_review_decision_is_detected() {
    let dir = temp_dir("tamper-review");
    let path = dir.join("p.plandiff");
    save(&reviewed_project(), &path).unwrap();
    exec(&path, "UPDATE comparisons SET result_json = replace(result_json, '\"dismissed\"', '\"confirmed\"');");
    assert!(matches!(open(&path), Err(ProjectError::Corrupt(m)) if m.contains("checksum")));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn truncated_and_foreign_files_fail_safely() {
    let dir = temp_dir("truncated");
    let path = dir.join("p.plandiff");
    save(&reviewed_project(), &path).unwrap();
    let bytes = fs::read(&path).unwrap();
    // Truncated in the middle (a copy interrupted half way).
    let half = dir.join("half.plandiff");
    fs::write(&half, &bytes[..bytes.len() / 2]).unwrap();
    assert!(open(&half).is_err());
    // Header destroyed.
    let zero = dir.join("zero.plandiff");
    let mut z = bytes.clone();
    z[..100].fill(0);
    fs::write(&zero, &z).unwrap();
    assert!(matches!(open(&zero), Err(ProjectError::NotAProject)));
    // A page in the middle overwritten with noise.
    let noisy = dir.join("noisy.plandiff");
    let mut n = bytes.clone();
    let mid = n.len() / 3 / 4096 * 4096;
    for (i, b) in n[mid..mid + 4096].iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(31).wrapping_add(7);
    }
    fs::write(&noisy, &n).unwrap();
    assert!(open(&noisy).is_err());
    // Not a database at all, an empty file, and an unrelated SQLite database.
    let pdf = dir.join("drawing.plandiff");
    fs::write(&pdf, &fixture().a).unwrap();
    assert!(matches!(open(&pdf), Err(ProjectError::NotAProject)));
    let empty = dir.join("empty.plandiff");
    fs::write(&empty, b"").unwrap();
    assert!(matches!(open(&empty), Err(ProjectError::NotAProject)));
    let other = dir.join("other.plandiff");
    exec(&other, "CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);");
    assert!(matches!(open(&other), Err(ProjectError::NotAProject)));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn truncated_project_recovers_from_backup() {
    let dir = temp_dir("truncated-bak");
    let path = dir.join("p.plandiff");
    let first = reviewed_project();
    save(&first, &path).unwrap();
    save(&first, &path).unwrap();
    let bytes = fs::read(&path).unwrap();
    fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    let (p, rep) = open(&path).unwrap();
    assert!(rep.recovered_from_backup);
    same_content(&first, &p);
    // The damaged file is left for the user; it is not overwritten by opening.
    assert_eq!(fs::read(&path).unwrap().len(), bytes.len() / 2);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn newer_format_is_refused_without_touching_the_file() {
    let dir = temp_dir("newer");
    let path = dir.join("p.plandiff");
    save(&reviewed_project(), &path).unwrap();
    exec(&path, &format!("PRAGMA user_version = {};", FORMAT_VERSION + 1));
    let before = fs::read(&path).unwrap();
    match open(&path) {
        Err(ProjectError::NewerFormat { found, supported }) => assert_eq!((found, supported), (FORMAT_VERSION + 1, FORMAT_VERSION)),
        other => panic!("expected NewerFormat, got {other:?}"),
    }
    assert_eq!(fs::read(&path).unwrap(), before);
    let _ = fs::remove_dir_all(dir);
}

/// Rewrite the stored comparison as a schema-1 result (before vector and text
/// comparison): the M5 fields are removed and the digest is recomputed.
fn downgrade_to_schema_1(path: &Path) -> ComparisonResult {
    let c = Connection::open(path).unwrap();
    let json: String = c.query_row("SELECT result_json FROM comparisons", [], |r| r.get(0)).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
    v["schema_version"] = 1.into();
    v.as_object_mut().unwrap().remove("analysis");
    v["timings"].as_object_mut().unwrap().remove("vector_text_ms");
    for s in ["vector_compare", "vector_tolerance_px", "text_compare"] {
        v["settings"].as_object_mut().unwrap().remove(s);
    }
    for ch in v["changes"].as_array_mut().unwrap() {
        let o = ch.as_object_mut().unwrap();
        o.remove("evidence_methods");
        o.remove("text");
    }
    let old = serde_json::to_string(&v).unwrap();
    c.execute(
        "UPDATE comparisons SET result_json = ?1, result_sha256 = ?2, schema_version = 1",
        params![old, sha256_hex(old.as_bytes())],
    )
    .unwrap();
    serde_json::from_str(&json).unwrap()
}

#[test]
fn schema_1_results_are_upgraded_with_decisions_intact() {
    let dir = temp_dir("migrate");
    let path = dir.join("p.plandiff");
    save(&reviewed_project(), &path).unwrap();
    let original = downgrade_to_schema_1(&path);
    let (p, rep) = open(&path).unwrap();
    assert!(rep.upgraded, "{rep:?}");
    assert!(rep.notes.iter().any(|n| n.contains("before vector and text comparison")), "{:?}", rep.notes);
    let r = &p.comparisons[0];
    assert_eq!(r.schema_version, SCHEMA_VERSION);
    assert_eq!(r.analysis, Default::default());
    assert_eq!(r.changes.len(), original.changes.len());
    for (a, b) in r.changes.iter().zip(&original.changes) {
        assert_eq!((&a.id, a.review_status, &a.review_history, &a.comments, a.bounds_revised), (&b.id, b.review_status, &b.review_history, &b.comments, b.bounds_revised));
        assert!(a.evidence_methods.is_empty() && a.text.is_none());
    }
    // Saving writes the current schema; reopening needs no upgrade.
    save(&p, &path).unwrap();
    let (again, rep2) = open(&path).unwrap();
    assert!(!rep2.upgraded);
    assert_eq!(again.comparisons, p.comparisons);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn newer_result_schema_is_refused() {
    let dir = temp_dir("newer-schema");
    let path = dir.join("p.plandiff");
    save(&reviewed_project(), &path).unwrap();
    let c = Connection::open(&path).unwrap();
    let json: String = c.query_row("SELECT result_json FROM comparisons", [], |r| r.get(0)).unwrap();
    let json = json.replacen(&format!("\"schema_version\":{SCHEMA_VERSION}"), &format!("\"schema_version\":{}", SCHEMA_VERSION + 1), 1);
    c.execute(
        "UPDATE comparisons SET result_json = ?1, result_sha256 = ?2, schema_version = ?3",
        params![json, sha256_hex(json.as_bytes()), SCHEMA_VERSION + 1],
    )
    .unwrap();
    drop(c);
    assert!(matches!(open(&path), Err(ProjectError::NewerResultSchema { .. })));
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn missing_embedded_document_is_detected() {
    let dir = temp_dir("missing");
    let path = dir.join("p.plandiff");
    save(&reviewed_project(), &path).unwrap();
    exec(&path, "PRAGMA foreign_keys = OFF; DELETE FROM sources WHERE rowid = 2;");
    assert!(matches!(open(&path), Err(ProjectError::MissingSource(_))));
    // Saving a project whose comparison lacks a source is refused up front.
    let mut p = reviewed_project();
    p.sources.pop();
    assert!(matches!(save(&p, &dir.join("q.plandiff")), Err(ProjectError::MissingSource(_))));
    assert!(!dir.join("q.plandiff").exists());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn other_engine_version_is_reported_not_hidden() {
    let dir = temp_dir("engine");
    let path = dir.join("p.plandiff");
    let mut p = reviewed_project();
    p.comparisons[0].engine_version = "0.0.9".into();
    save(&p, &path).unwrap();
    let (back, rep) = open(&path).unwrap();
    assert!(rep.notes.iter().any(|n| n.contains("different engine version")), "{:?}", rep.notes);
    assert_eq!(back.comparisons[0].engine_version, "0.0.9", "the original engine version is kept, not overwritten");
    let _ = fs::remove_dir_all(dir);
}

/// Scenario 14: a cancelled comparison changes nothing in an open project.
#[test]
fn cancelled_comparison_leaves_the_project_unchanged() {
    let dir = temp_dir("cancel");
    let path = dir.join("p.plandiff");
    let p = reviewed_project();
    save(&p, &path).unwrap();
    let before = fs::read(&path).unwrap();
    let (mut open_p, _) = open(&path).unwrap();
    let token = CancelToken::new();
    token.cancel();
    let f = fixture();
    let outcome = compare_bytes(
        SourceBytes { bytes: &f.b, file_name: "b.pdf", page: 0 },
        SourceBytes { bytes: &f.a, file_name: "a.pdf", page: 0 },
        &ComparisonSettings::default(),
        &token,
        &|_| {},
    );
    assert!(matches!(outcome, Err(CoreError::Cancelled)));
    if let Ok(c) = outcome {
        open_p.upsert_comparison(c.result);
    }
    same_content(&p, &open_p);
    assert_eq!(fs::read(&path).unwrap(), before);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn sources_are_deduplicated_and_pruned() {
    let f = fixture();
    let mut p = reviewed_project();
    p.add_source(EmbeddedSource::new("copy of A.pdf", f.a.clone()));
    assert_eq!(p.sources.len(), 2);
    p.add_source(EmbeddedSource::new("unused.bin", vec![1, 2, 3]));
    assert_eq!(p.sources.len(), 3);
    p.prune_sources();
    assert_eq!(p.sources.len(), 2);
    p.comparisons.clear();
    p.prune_sources();
    assert!(p.sources.is_empty());
}

/// Re-running a comparison with new settings never loses review work: an
/// unreviewed comparison is replaced, a reviewed one is kept and the new one
/// placed after it, and settings compared before return the saved result.
#[test]
fn rerun_replaces_unreviewed_and_keeps_reviewed_comparisons() {
    let f = fixture();
    let mut rerun = f.result.clone();
    rerun.comparison_id = "cmp-rerun".into();
    rerun.settings.ignore_regions = vec![plandiff_contracts::Rect::new(10.0, 10.0, 50.0, 50.0)];

    // Unreviewed: replaced in place.
    let mut p = Project::new("p");
    p.add_source(EmbeddedSource::new("a.pdf", f.a.clone()));
    p.add_source(EmbeddedSource::new("b.pdf", f.b.clone()));
    p.upsert_comparison(f.result.clone());
    assert_eq!(p.add_rerun(&f.result.comparison_id, rerun.clone()), RerunPlacement::Replaced);
    assert_eq!(p.comparisons.len(), 1);
    assert_eq!(p.comparisons[0].comparison_id, "cmp-rerun");
    assert_eq!(p.sources.len(), 2, "the re-run uses the same documents");

    // Reviewed: kept, new one right after it.
    let mut p = reviewed_project();
    let mut other = f.result.clone();
    other.comparison_id = "cmp-other".into();
    p.upsert_comparison(other);
    let before = p.comparisons[0].clone();
    assert_eq!(p.add_rerun(&before.comparison_id, rerun.clone()), RerunPlacement::AddedBeside);
    let ids: Vec<_> = p.comparisons.iter().map(|c| c.comparison_id.as_str()).collect();
    assert_eq!(ids, [before.comparison_id.as_str(), "cmp-rerun", "cmp-other"]);
    assert_eq!(p.comparisons[0], before, "review decisions untouched");

    // Same settings again: the saved comparison (with its own reviews) comes back.
    let mut again = rerun.clone();
    again.changes.clear();
    match p.add_rerun(&before.comparison_id, again) {
        RerunPlacement::AlreadyPresent(c) => assert_eq!(c, rerun),
        other => panic!("{other:?}"),
    }
    assert_eq!(p.comparisons.len(), 3);
    p.check_references().unwrap();
}
