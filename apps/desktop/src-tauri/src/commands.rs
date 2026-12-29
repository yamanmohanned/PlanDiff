use plandiff_contracts::{now_ms, ChangeRecord, ComparisonResult, ComparisonSettings, ReviewComment, ReviewEvent, ReviewStatus};
use plandiff_core::{compare_bytes, png_gray, png_rgba, report, CancelToken, Comparison, SourceBytes, Stage};
use plandiff_project::{EmbeddedSource, OpenReport, Project, ReportSettings, RerunPlacement};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{ipc::Response, AppHandle, Emitter, Manager, State};

/// Evidence rasters for one comparison. Not saved: rebuilt from the embedded
/// documents when a project is reopened.
struct Evidence {
    comparison: Comparison,
    /// Encoded evidence layers, created on first request.
    layer_cache: HashMap<String, Arc<Vec<u8>>>,
}

/// The open project. `project.comparisons` holds the authoritative records,
/// including every review decision.
struct Doc {
    project: Project,
    path: Option<PathBuf>,
    dirty: bool,
    /// Incremented on every change; lets autosave skip unchanged projects.
    revision: u64,
    autosaved_revision: u64,
}

impl Default for Doc {
    fn default() -> Self {
        Self { project: Project::new("Untitled project"), path: None, dirty: false, revision: 0, autosaved_revision: 0 }
    }
}

impl Doc {
    fn touch(&mut self) {
        self.dirty = true;
        self.revision += 1;
    }
}

#[derive(Default)]
pub struct AppState {
    doc: Mutex<Doc>,
    evidence: Mutex<HashMap<String, Evidence>>,
    jobs: Mutex<HashMap<String, CancelToken>>,
    /// Serialises saves and autosaves so two never write at once.
    save_lock: tauri::async_runtime::Mutex<()>,
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Files passed on the command line ("Open with", file associations, scripted
/// review). Only existing regular files are returned; at most two are used.
#[tauri::command]
pub fn startup_files() -> Vec<String> {
    std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-'))
        .filter(|a| std::path::Path::new(a).is_file())
        .take(2)
        .collect()
}

#[tauri::command]
pub async fn inspect_document(path: String) -> Result<plandiff_import::DocumentInfo, String> {
    tauri::async_runtime::spawn_blocking(move || plandiff_import::inspect_file(&PathBuf::from(path), &Default::default()).map_err(err))
        .await
        .map_err(err)?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareRequest {
    job_id: String,
    original_path: String,
    original_page: u32,
    revised_path: String,
    revised_page: u32,
    settings: Option<ComparisonSettings>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress {
    job_id: String,
    stage: Stage,
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into())
}

/// Run a cancellable comparison off the UI thread, reporting progress events.
async fn run_job(
    app: &AppHandle,
    state: &AppState,
    job_id: &str,
    work: impl FnOnce(&CancelToken, &dyn Fn(Stage)) -> Result<Comparison, String> + Send + 'static,
) -> Result<Comparison, String> {
    let token = CancelToken::new();
    state.jobs.lock().map_err(err)?.insert(job_id.to_string(), token.clone());
    let progress_app = app.clone();
    let job = job_id.to_string();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        work(&token, &|stage| {
            let _ = progress_app.emit("comparison-progress", Progress { job_id: job.clone(), stage });
        })
    })
    .await
    .map_err(err);
    state.jobs.lock().map_err(err)?.remove(job_id);
    outcome?
}

/// Compare two files and add the comparison (and both documents) to the open
/// project. Nothing is added unless the comparison completes.
#[tauri::command]
pub async fn run_comparison(app: AppHandle, state: State<'_, AppState>, request: CompareRequest) -> Result<ComparisonResult, String> {
    let limits = plandiff_import::ImportLimits::default();
    let (pa, pb) = (PathBuf::from(&request.original_path), PathBuf::from(&request.revised_path));
    let (na, nb) = (file_name(&pa), file_name(&pb));
    let (oa, ob) = (request.original_page, request.revised_page);
    let settings = request.settings.unwrap_or_default();
    // The bytes that are compared are exactly the bytes embedded in the project.
    let (a, b) = tauri::async_runtime::spawn_blocking(move || -> Result<(Vec<u8>, Vec<u8>), String> {
        Ok((plandiff_import::read_source(&pa, &limits).map_err(err)?, plandiff_import::read_source(&pb, &limits).map_err(err)?))
    })
    .await
    .map_err(err)??;
    let (a, b) = (Arc::new(a), Arc::new(b));
    let (wa, wb, wna, wnb) = (a.clone(), b.clone(), na.clone(), nb.clone());
    let comparison = run_job(&app, &state, &request.job_id, move |token, progress| {
        compare_bytes(
            SourceBytes { bytes: &wa, file_name: &wna, page: oa },
            SourceBytes { bytes: &wb, file_name: &wnb, page: ob },
            &settings,
            token,
            progress,
        )
        .map_err(err)
    })
    .await?;
    let mut comparison = comparison;
    let result = {
        let mut doc = state.doc.lock().map_err(err)?;
        // The same documents, pages and settings give the same comparison id. If
        // that comparison already carries review work, keep the saved records
        // (decisions are never dropped or re-attached by a re-run).
        let reviewed = doc
            .project
            .comparisons
            .iter()
            .find(|c| c.comparison_id == comparison.result.comparison_id)
            .filter(|c| c.changes.iter().any(|ch| ch.review_status != ReviewStatus::Pending || !ch.comments.is_empty()))
            .cloned();
        match reviewed {
            Some(saved) => {
                comparison.result = saved.clone();
                saved
            }
            None => {
                doc.project.add_source(EmbeddedSource::new(na, Arc::unwrap_or_clone(a)));
                doc.project.add_source(EmbeddedSource::new(nb, Arc::unwrap_or_clone(b)));
                doc.project.upsert_comparison(comparison.result.clone());
                doc.touch();
                comparison.result.clone()
            }
        }
    };
    state
        .evidence
        .lock()
        .map_err(err)?
        .insert(result.comparison_id.clone(), Evidence { comparison, layer_cache: HashMap::new() });
    Ok(result)
}

#[tauri::command]
pub fn cancel_comparison(state: State<'_, AppState>, job_id: String) -> Result<bool, String> {
    Ok(match state.jobs.lock().map_err(err)?.get(&job_id) {
        Some(t) => {
            t.cancel();
            true
        }
        None => false,
    })
}

/// Evidence layer as PNG bytes: original (aligned), revised, overlay, changes, heatmap.
#[tauri::command]
pub async fn get_layer(state: State<'_, AppState>, comparison_id: String, layer: String) -> Result<Response, String> {
    let mut map = state.evidence.lock().map_err(err)?;
    let stored = map.get_mut(&comparison_id).ok_or("the evidence for this comparison is not loaded")?;
    if let Some(bytes) = stored.layer_cache.get(&layer) {
        return Ok(Response::new(bytes.as_ref().clone()));
    }
    let c = &stored.comparison;
    let bytes = match layer.as_str() {
        "original" => png_gray(&c.layers.aligned_original),
        "revised" => png_gray(&c.revised),
        "overlay" => png_rgba(&plandiff_raster_diff::render_overlay(&c.layers, &c.revised)),
        "changes" => png_rgba(&plandiff_raster_diff::render_changes_only(&c.layers)),
        "heatmap" => png_rgba(&plandiff_raster_diff::render_heatmap(&c.layers, c.result.settings.tolerance_px)),
        other => return Err(format!("unknown layer {other}")),
    };
    let bytes = Arc::new(bytes);
    stored.layer_cache.insert(layer, bytes.clone());
    Ok(Response::new(bytes.as_ref().clone()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewUpdate {
    comparison_id: String,
    change_id: String,
    reviewer: String,
    status: Option<ReviewStatus>,
    comment: Option<String>,
}

/// Apply a reviewer decision to the authoritative record; returns the updated record.
#[tauri::command]
pub fn set_review(state: State<'_, AppState>, update: ReviewUpdate) -> Result<ChangeRecord, String> {
    let mut doc = state.doc.lock().map_err(err)?;
    let result = doc
        .project
        .comparisons
        .iter_mut()
        .find(|c| c.comparison_id == update.comparison_id)
        .ok_or("unknown comparison")?;
    let change = result.changes.iter_mut().find(|c| c.id == update.change_id).ok_or("unknown change")?;
    let reviewer = if update.reviewer.trim().is_empty() { "Reviewer".to_string() } else { update.reviewer.trim().chars().take(80).collect() };
    let now = now_ms();
    let mut changed = false;
    if let Some(status) = update.status {
        if status != change.review_status {
            change.review_history.push(ReviewEvent { author: reviewer.clone(), from: change.review_status, to: status, at_ms: now });
            change.review_status = status;
            changed = true;
        }
    }
    if let Some(text) = update.comment {
        let text: String = text.trim().chars().take(4000).collect();
        if !text.is_empty() {
            change.comments.push(ReviewComment { author: reviewer, text, created_at_ms: now });
            changed = true;
        }
    }
    if changed {
        change.modified_at_ms = now;
    }
    let out = change.clone();
    if changed {
        doc.touch();
    }
    Ok(out)
}

/// Atomic write: temp file in the same directory, then rename.
fn write_atomic(target: &Path, body: &[u8], ext: &str) -> Result<(), String> {
    let tmp = target.with_extension(format!("{ext}.tmp"));
    std::fs::write(&tmp, body).map_err(err)?;
    std::fs::rename(&tmp, target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        err(e)
    })
}

/// Write a report of the authoritative records to a user-chosen path (from the
/// save dialog). Every format is read back and checked against the records
/// before anything is written; a report that fails the check is not saved.
#[tauri::command]
pub async fn export_report(state: State<'_, AppState>, comparison_id: String, path: String, format: String) -> Result<(), String> {
    let (result, ctx) = {
        let doc = state.doc.lock().map_err(err)?;
        let r = doc.project.comparisons.iter().find(|c| c.comparison_id == comparison_id).ok_or("unknown comparison")?.clone();
        let ctx = plandiff_report::ReportContext {
            project_name: doc.project.meta.name.clone(),
            author: doc.project.report.author.clone(),
            include_dismissed: doc.project.report.include_dismissed,
            generated_at_ms: now_ms(),
        };
        (r, ctx)
    };
    // The sheet image for the PDF comes from the loaded evidence, when there is any.
    let overlay = if format == "pdf" {
        let map = state.evidence.lock().map_err(err)?;
        map.get(&comparison_id).map(|e| plandiff_raster_diff::render_overlay(&e.comparison.layers, &e.comparison.revised))
    } else {
        None
    };
    let target = PathBuf::from(&path);
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let body: Vec<u8> = match format.as_str() {
            "json" | "csv" => {
                let mut r = result.clone();
                if !ctx.include_dismissed {
                    r.changes.retain(|c| c.review_status != ReviewStatus::Dismissed);
                }
                if format == "json" {
                    report::to_json(&r).into_bytes()
                } else {
                    let csv = report::to_csv(&r);
                    report::validate_csv(&r, &csv)?;
                    csv.into_bytes()
                }
            }
            "pdf" => {
                let pdf = plandiff_report::to_pdf(&result, &ctx, overlay.as_ref());
                plandiff_report::validate_pdf(&result, &ctx, &pdf).map_err(|e| format!("the PDF report failed its check and was not saved: {e}"))?;
                pdf
            }
            "xlsx" => {
                let x = plandiff_report::to_xlsx(&result, &ctx)?;
                plandiff_report::validate_xlsx(&result, &ctx, &x).map_err(|e| format!("the Excel report failed its check and was not saved: {e}"))?;
                x
            }
            other => return Err(format!("unsupported report format {other}")),
        };
        write_atomic(&target, &body, &format)
    })
    .await
    .map_err(err)?
}

// ---------------------------------------------------------------- projects

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    project_id: String,
    name: String,
    path: Option<String>,
    dirty: bool,
    report: ReportSettings,
    /// Comparisons in display order (authoritative records with review state).
    comparisons: Vec<ComparisonResult>,
    /// Comparison ids whose evidence rasters are loaded.
    evidence_ready: Vec<String>,
    /// Size of the embedded documents, in bytes.
    embedded_bytes: u64,
}

fn info(state: &AppState) -> Result<ProjectInfo, String> {
    let doc = state.doc.lock().map_err(err)?;
    let ready = state.evidence.lock().map_err(err)?;
    Ok(ProjectInfo {
        project_id: doc.project.meta.project_id.clone(),
        name: doc.project.meta.name.clone(),
        path: doc.path.as_ref().map(|p| p.to_string_lossy().into_owned()),
        dirty: doc.dirty,
        report: doc.project.report.clone(),
        comparisons: doc.project.comparisons.clone(),
        evidence_ready: doc
            .project
            .comparisons
            .iter()
            .filter(|c| ready.contains_key(&c.comparison_id))
            .map(|c| c.comparison_id.clone())
            .collect(),
        embedded_bytes: doc.project.sources.iter().map(|s| s.bytes.len() as u64).sum(),
    })
}

#[tauri::command]
pub fn project_info(state: State<'_, AppState>) -> Result<ProjectInfo, String> {
    info(&state)
}

/// Start an empty project. The caller has already asked about unsaved changes.
#[tauri::command]
pub fn new_project(app: AppHandle, state: State<'_, AppState>) -> Result<ProjectInfo, String> {
    let old_id = {
        let mut doc = state.doc.lock().map_err(err)?;
        let id = doc.project.meta.project_id.clone();
        *doc = Doc::default();
        id
    };
    state.evidence.lock().map_err(err)?.clear();
    remove_recovery(&app, &old_id);
    info(&state)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectEdit {
    name: Option<String>,
    report: Option<ReportSettings>,
    /// Remove this comparison (and any documents no other comparison uses).
    remove_comparison: Option<String>,
}

#[tauri::command]
pub fn edit_project(state: State<'_, AppState>, edit: ProjectEdit) -> Result<ProjectInfo, String> {
    {
        let mut doc = state.doc.lock().map_err(err)?;
        if let Some(name) = edit.name {
            let name: String = name.trim().chars().take(200).collect();
            if !name.is_empty() && name != doc.project.meta.name {
                doc.project.meta.name = name;
                doc.touch();
            }
        }
        if let Some(mut r) = edit.report {
            r.author = r.author.trim().chars().take(80).collect();
            if r.default_format != "json" {
                r.default_format = "csv".into();
            }
            if r != doc.project.report {
                doc.project.report = r;
                doc.touch();
            }
        }
        if let Some(id) = edit.remove_comparison {
            let before = doc.project.comparisons.len();
            doc.project.comparisons.retain(|c| c.comparison_id != id);
            if doc.project.comparisons.len() != before {
                doc.project.prune_sources();
                doc.touch();
                state.evidence.lock().map_err(err)?.remove(&id);
            }
        }
    }
    info(&state)
}

fn with_extension(path: PathBuf) -> PathBuf {
    if path.extension().map(|e| e.eq_ignore_ascii_case(plandiff_project::EXTENSION)).unwrap_or(false) {
        path
    } else {
        let mut s = path.into_os_string();
        s.push(".");
        s.push(plandiff_project::EXTENSION);
        PathBuf::from(s)
    }
}

/// Save to `path` (Save As) or to the project's current path.
#[tauri::command]
pub async fn save_project(app: AppHandle, state: State<'_, AppState>, path: Option<String>) -> Result<ProjectInfo, String> {
    let _guard = state.save_lock.lock().await;
    let (project, target, revision) = {
        let doc = state.doc.lock().map_err(err)?;
        let target = match path {
            Some(p) => with_extension(PathBuf::from(p)),
            None => doc.path.clone().ok_or("choose where to save the project")?,
        };
        (doc.project.clone(), target, doc.revision)
    };
    let (p, t) = (project.clone(), target.clone());
    tauri::async_runtime::spawn_blocking(move || plandiff_project::save(&p, &t)).await.map_err(err)?.map_err(err)?;
    {
        let mut doc = state.doc.lock().map_err(err)?;
        if doc.project.meta.project_id == project.meta.project_id {
            doc.path = Some(target);
            doc.project.meta.saved_with_engine = plandiff_contracts::ENGINE_VERSION.to_string();
            // Changes made while the save ran stay unsaved (and autosaved).
            if doc.revision == revision {
                doc.dirty = false;
                remove_recovery(&app, &project.meta.project_id);
            }
        }
    }
    info(&state)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    project: ProjectInfo,
    notes: Vec<String>,
    recovered_from_backup: bool,
}

fn install(state: &AppState, project: Project, path: Option<PathBuf>, report: &OpenReport, dirty: bool) -> Result<Opened, String> {
    {
        let mut doc = state.doc.lock().map_err(err)?;
        let revision = doc.revision + 1;
        let dirty = dirty || report.upgraded;
        *doc = Doc { project, path, dirty, revision, autosaved_revision: if dirty { 0 } else { revision } };
    }
    state.evidence.lock().map_err(err)?.clear();
    Ok(Opened { project: info(state)?, notes: report.notes.clone(), recovered_from_backup: report.recovered_from_backup })
}

/// Open a project file. The caller has already asked about unsaved changes.
#[tauri::command]
pub async fn open_project(app: AppHandle, state: State<'_, AppState>, path: String) -> Result<Opened, String> {
    let p = PathBuf::from(&path);
    let q = p.clone();
    let (project, report) =
        tauri::async_runtime::spawn_blocking(move || plandiff_project::open(&q)).await.map_err(err)?.map_err(err)?;
    let old = state.doc.lock().map_err(err)?.project.meta.project_id.clone();
    if old != project.meta.project_id {
        remove_recovery(&app, &old);
    }
    install(&state, project, Some(p), &report, false)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvidenceCheck {
    comparison_id: String,
    /// The rebuilt detections match the saved records exactly (ids, categories, bounds).
    matches_saved: bool,
    note: Option<String>,
}

/// Rebuild the evidence rasters of a saved comparison from its embedded
/// documents. The saved records and review decisions stay authoritative; when
/// the rebuilt detections differ (for example after an engine update) the
/// caller is told so instead of the records being replaced.
#[tauri::command]
pub async fn load_evidence(app: AppHandle, state: State<'_, AppState>, job_id: String, comparison_id: String) -> Result<EvidenceCheck, String> {
    let (saved, a, b) = {
        let doc = state.doc.lock().map_err(err)?;
        let r = doc.project.comparisons.iter().find(|c| c.comparison_id == comparison_id).ok_or("unknown comparison")?.clone();
        let a = doc.project.source(&r.original.sha256).ok_or("the original document is missing from the project")?.clone();
        let b = doc.project.source(&r.revised.sha256).ok_or("the revised document is missing from the project")?.clone();
        (r, a, b)
    };
    let s = saved.clone();
    let mut comparison = run_job(&app, &state, &job_id, move |token, progress| {
        compare_bytes(
            SourceBytes { bytes: &a.bytes, file_name: &s.original.file_name, page: s.original.page_index },
            SourceBytes { bytes: &b.bytes, file_name: &s.revised.file_name, page: s.revised.page_index },
            &s.settings,
            token,
            progress,
        )
        .map_err(err)
    })
    .await?;
    let key = |c: &ChangeRecord| (c.id.clone(), c.category, c.bounds_revised);
    let matches_saved = comparison.result.comparison_id == saved.comparison_id
        && comparison.result.changes.iter().map(key).eq(saved.changes.iter().map(key));
    let note = (!matches_saved).then(|| {
        format!(
            "Rebuilding the evidence found {} change(s); the saved comparison has {}. The saved records and your review decisions are shown as saved. Re-run the comparison to review it with engine {}.",
            comparison.result.changes.len(),
            saved.changes.len(),
            plandiff_contracts::ENGINE_VERSION
        )
    });
    // The evidence keeps the saved, authoritative result.
    comparison.result = saved;
    state.evidence.lock().map_err(err)?.insert(comparison_id.clone(), Evidence { comparison, layer_cache: HashMap::new() });
    Ok(EvidenceCheck { comparison_id, matches_saved, note })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RerunRequest {
    job_id: String,
    comparison_id: String,
    /// Replace the ignore areas (revised-sheet pixels). `None` keeps them.
    ignore_regions: Option<Vec<plandiff_contracts::Rect>>,
    /// Manual alignment from point pairs: (point on the aligned original as
    /// shown, matching point on the revised sheet). `None` keeps the current
    /// alignment; an empty list returns to automatic alignment.
    control_points: Option<Vec<(plandiff_contracts::Point, plandiff_contracts::Point)>>,
    /// PDF layer choices, matched by name in both revisions. `None` keeps the
    /// current choices; an empty list returns to each file's default layers.
    layers: Option<Vec<plandiff_contracts::LayerChoice>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComparisonLayers {
    original: Vec<plandiff_import::PdfLayer>,
    revised: Vec<plandiff_import::PdfLayer>,
    /// The reviewer's current choices for this comparison.
    chosen: Vec<plandiff_contracts::LayerChoice>,
}

/// The PDF layers of a saved comparison's two documents, as each file
/// declares them, and the reviewer's current choices.
#[tauri::command]
pub async fn comparison_layers(state: State<'_, AppState>, comparison_id: String) -> Result<ComparisonLayers, String> {
    let (chosen, a, b) = {
        let doc = state.doc.lock().map_err(err)?;
        let r = doc.project.comparisons.iter().find(|c| c.comparison_id == comparison_id).ok_or("unknown comparison")?;
        let a = doc.project.source(&r.original.sha256).ok_or("the original document is missing from the project")?.clone();
        let b = doc.project.source(&r.revised.sha256).ok_or("the revised document is missing from the project")?.clone();
        (r.settings.layers.clone(), a, b)
    };
    tauri::async_runtime::spawn_blocking(move || {
        Ok(ComparisonLayers {
            original: plandiff_import::list_layers(&a.bytes).map_err(err)?,
            revised: plandiff_import::list_layers(&b.bytes).map_err(err)?,
            chosen,
        })
    })
    .await
    .map_err(err)?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rerun {
    result: ComparisonResult,
    /// The earlier comparison was replaced (it had no review decisions or
    /// comments); otherwise both are kept in the project.
    replaced: bool,
}

/// Compare a saved comparison's documents again with changed ignore areas or
/// a manual alignment. The new comparison joins the project; the earlier one
/// is replaced only when nobody has reviewed it, so decisions are never lost
/// or moved onto different records.
#[tauri::command]
pub async fn rerun_comparison(app: AppHandle, state: State<'_, AppState>, request: RerunRequest) -> Result<Rerun, String> {
    let (saved, a, b) = {
        let doc = state.doc.lock().map_err(err)?;
        let r = doc.project.comparisons.iter().find(|c| c.comparison_id == request.comparison_id).ok_or("unknown comparison")?.clone();
        let a = doc.project.source(&r.original.sha256).ok_or("the original document is missing from the project")?.clone();
        let b = doc.project.source(&r.revised.sha256).ok_or("the revised document is missing from the project")?.clone();
        (r, a, b)
    };
    let settings = plandiff_core::rerun_settings_with_layers(&saved, request.ignore_regions, request.control_points, request.layers)?;
    let s = saved.clone();
    let st = settings.clone();
    let mut comparison = run_job(&app, &state, &request.job_id, move |token, progress| {
        compare_bytes(
            SourceBytes { bytes: &a.bytes, file_name: &s.original.file_name, page: s.original.page_index },
            SourceBytes { bytes: &b.bytes, file_name: &s.revised.file_name, page: s.revised.page_index },
            &st,
            token,
            progress,
        )
        .map_err(err)
    })
    .await?;
    let (result, replaced) = {
        let mut doc = state.doc.lock().map_err(err)?;
        match doc.project.add_rerun(&saved.comparison_id, comparison.result.clone()) {
            RerunPlacement::AlreadyPresent(existing) => {
                // These exact settings were compared before: show that comparison as saved.
                comparison.result = existing.clone();
                (existing, false)
            }
            placement => {
                doc.touch();
                (comparison.result.clone(), placement == RerunPlacement::Replaced)
            }
        }
    };
    {
        let mut ev = state.evidence.lock().map_err(err)?;
        if replaced {
            ev.remove(&saved.comparison_id);
        }
        ev.insert(result.comparison_id.clone(), Evidence { comparison, layer_cache: HashMap::new() });
    }
    Ok(Rerun { result, replaced })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchRequest {
    job_id: String,
    original_path: String,
    revised_path: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MatchProgress {
    job_id: String,
    /// "original" or "revised".
    set: &'static str,
    done: usize,
    total: usize,
}

/// Pair the sheets of two drawing sets. Read-only: nothing is added to the
/// project until the reviewer compares a pair.
#[tauri::command]
pub async fn match_sheets(app: AppHandle, state: State<'_, AppState>, request: MatchRequest) -> Result<plandiff_sheets::SetMatch, String> {
    let token = CancelToken::new();
    state.jobs.lock().map_err(err)?.insert(request.job_id.clone(), token.clone());
    let job = request.job_id.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || -> Result<plandiff_sheets::SetMatch, String> {
        let limits = plandiff_import::ImportLimits::default();
        let mut sets = Vec::new();
        for (set, path) in [("original", &request.original_path), ("revised", &request.revised_path)] {
            let p = PathBuf::from(path);
            let bytes = plandiff_import::read_source(&p, &limits).map_err(err)?;
            let fps = plandiff_sheets::fingerprint_document(&bytes, &file_name(&p), &limits, &|| token.is_cancelled(), &|done, total| {
                let _ = app.emit("match-progress", MatchProgress { job_id: job.clone(), set, done, total });
            })
            .map_err(err)?;
            sets.push(fps);
        }
        Ok(plandiff_sheets::match_sets(&sets[0], &sets[1]))
    })
    .await
    .map_err(err);
    state.jobs.lock().map_err(err)?.remove(&request.job_id);
    outcome?
}

// ---------------------------------------------------------------- autosave and recovery

fn recovery_dir(app: &AppHandle) -> Option<PathBuf> {
    app.path().app_local_data_dir().ok().map(|d| d.join("recovery"))
}

/// Project ids name recovery files, so only plain ids are accepted.
fn safe_id(id: &str) -> Option<&str> {
    (!id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some(id)
}

fn remove_recovery(app: &AppHandle, project_id: &str) {
    if let (Some(dir), Some(id)) = (recovery_dir(app), safe_id(project_id)) {
        for name in [format!("{id}.plandiff"), format!("{id}.plandiff.bak"), format!("{id}.json")] {
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryEntry {
    project_id: String,
    name: String,
    /// Where the project was last saved by the user, if it ever was.
    original_path: Option<String>,
    autosaved_at_ms: u64,
    comparisons: usize,
}

/// Write unsaved changes to the recovery folder. Returns true when something
/// was written. The user's own project file is never touched by autosave.
#[tauri::command]
pub async fn autosave(app: AppHandle, state: State<'_, AppState>) -> Result<bool, String> {
    let _guard = state.save_lock.lock().await;
    let (project, path, revision) = {
        let doc = state.doc.lock().map_err(err)?;
        if !doc.dirty || doc.revision == doc.autosaved_revision || doc.project.comparisons.is_empty() {
            return Ok(false);
        }
        (doc.project.clone(), doc.path.clone(), doc.revision)
    };
    let dir = recovery_dir(&app).ok_or("no folder for recovery files")?;
    let id = safe_id(&project.meta.project_id).ok_or("invalid project id")?.to_string();
    let entry = RecoveryEntry {
        project_id: id.clone(),
        name: project.meta.name.clone(),
        original_path: path.map(|p| p.to_string_lossy().into_owned()),
        autosaved_at_ms: now_ms(),
        comparisons: project.comparisons.len(),
    };
    let wid = id.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        std::fs::create_dir_all(&dir).map_err(err)?;
        plandiff_project::save(&project, &dir.join(format!("{wid}.plandiff"))).map_err(err)?;
        write_atomic(&dir.join(format!("{wid}.json")), serde_json::to_string(&entry).map_err(err)?.as_bytes(), "json")
    })
    .await
    .map_err(err)??;
    let mut doc = state.doc.lock().map_err(err)?;
    if doc.project.meta.project_id == id {
        doc.autosaved_revision = revision;
        if !doc.dirty {
            // Saved by the user while autosave ran: the recovery copy is stale.
            drop(doc);
            remove_recovery(&app, &id);
        }
    }
    Ok(true)
}

/// Recovery files left by a session that ended without saving (a crash or a
/// forced quit). Unreadable entries are skipped.
#[tauri::command]
pub fn list_recovery(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<RecoveryEntry>, String> {
    let Some(dir) = recovery_dir(&app) else { return Ok(vec![]) };
    let current = state.doc.lock().map_err(err)?.project.meta.project_id.clone();
    let Ok(rd) = std::fs::read_dir(&dir) else { return Ok(vec![]) };
    let mut out: Vec<RecoveryEntry> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "json").unwrap_or(false))
        .filter_map(|e| serde_json::from_slice::<RecoveryEntry>(&std::fs::read(e.path()).ok()?).ok())
        .filter(|r| safe_id(&r.project_id).is_some() && r.project_id != current)
        .filter(|r| dir.join(format!("{}.plandiff", r.project_id)).is_file())
        .collect();
    out.sort_by_key(|r| std::cmp::Reverse(r.autosaved_at_ms));
    Ok(out)
}

#[tauri::command]
pub async fn restore_recovery(app: AppHandle, state: State<'_, AppState>, project_id: String) -> Result<Opened, String> {
    let dir = recovery_dir(&app).ok_or("no folder for recovery files")?;
    let id = safe_id(&project_id).ok_or("invalid recovery entry")?.to_string();
    let entry: RecoveryEntry =
        serde_json::from_slice(&std::fs::read(dir.join(format!("{id}.json"))).map_err(err)?).map_err(err)?;
    let file = dir.join(format!("{id}.plandiff"));
    let (project, mut report) =
        tauri::async_runtime::spawn_blocking(move || plandiff_project::open(&file)).await.map_err(err)?.map_err(err)?;
    report.notes.insert(0, "Recovered unsaved changes from the last session. Save the project to keep them.".into());
    // The recovery copy stays until the user saves or discards.
    install(&state, project, entry.original_path.map(PathBuf::from), &report, true)
}

#[tauri::command]
pub fn discard_recovery(app: AppHandle, project_id: String) -> Result<(), String> {
    safe_id(&project_id).ok_or("invalid recovery entry")?;
    remove_recovery(&app, &project_id);
    Ok(())
}

/// Called when the user chooses to close without saving: forget autosaved changes.
#[tauri::command]
pub fn discard_unsaved(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let id = state.doc.lock().map_err(err)?.project.meta.project_id.clone();
    remove_recovery(&app, &id);
    Ok(())
}

/// True when closing now would lose changes.
#[tauri::command]
pub fn has_unsaved(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.unsaved())
}

impl AppState {
    pub fn unsaved(&self) -> bool {
        self.doc.lock().map(|d| d.dirty && !d.project.comparisons.is_empty()).unwrap_or(false)
    }
}

/// Close the window for good (after the user answered the unsaved-changes question).
#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}
