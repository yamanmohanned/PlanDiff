use plandiff_contracts::{now_ms, ChangeRecord, ComparisonResult, ComparisonSettings, ReviewComment, ReviewEvent, ReviewStatus};
use plandiff_core::{compare_files, png_gray, png_rgba, report, CancelToken, Comparison, Stage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tauri::{ipc::Response, AppHandle, Emitter, State};

/// A finished comparison kept in memory for the workspace.
struct Stored {
    comparison: Comparison,
    /// Encoded evidence layers, created on first request.
    layer_cache: HashMap<String, Arc<Vec<u8>>>,
}

#[derive(Default)]
pub struct AppState {
    comparisons: Mutex<HashMap<String, Stored>>,
    jobs: Mutex<HashMap<String, CancelToken>>,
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

#[tauri::command]
pub async fn run_comparison(app: AppHandle, state: State<'_, AppState>, request: CompareRequest) -> Result<ComparisonResult, String> {
    let token = CancelToken::new();
    state.jobs.lock().map_err(err)?.insert(request.job_id.clone(), token.clone());
    let job = request.job_id.clone();
    let progress_app = app.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let settings = request.settings.unwrap_or_default();
        compare_files(
            &PathBuf::from(&request.original_path),
            request.original_page,
            &PathBuf::from(&request.revised_path),
            request.revised_page,
            &settings,
            &token,
            &|stage| {
                let _ = progress_app.emit("comparison-progress", Progress { job_id: job.clone(), stage });
            },
        )
    })
    .await
    .map_err(err)?;
    state.jobs.lock().map_err(err)?.remove(&request.job_id);
    let comparison = outcome.map_err(err)?;
    let result = comparison.result.clone();
    state
        .comparisons
        .lock()
        .map_err(err)?
        .insert(result.comparison_id.clone(), Stored { comparison, layer_cache: HashMap::new() });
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
    let mut map = state.comparisons.lock().map_err(err)?;
    let stored = map.get_mut(&comparison_id).ok_or("unknown comparison")?;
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
    let mut map = state.comparisons.lock().map_err(err)?;
    let stored = map.get_mut(&update.comparison_id).ok_or("unknown comparison")?;
    let change = stored
        .comparison
        .result
        .changes
        .iter_mut()
        .find(|c| c.id == update.change_id)
        .ok_or("unknown change")?;
    let reviewer = if update.reviewer.trim().is_empty() { "Reviewer".to_string() } else { update.reviewer.trim().chars().take(80).collect() };
    let now = now_ms();
    if let Some(status) = update.status {
        if status != change.review_status {
            change.review_history.push(ReviewEvent { author: reviewer.clone(), from: change.review_status, to: status, at_ms: now });
            change.review_status = status;
        }
    }
    if let Some(text) = update.comment {
        let text: String = text.trim().chars().take(4000).collect();
        if !text.is_empty() {
            change.comments.push(ReviewComment { author: reviewer, text, created_at_ms: now });
        }
    }
    change.modified_at_ms = now;
    Ok(change.clone())
}

/// Write the authoritative records to a user-chosen path (from the save dialog).
#[tauri::command]
pub fn export_report(state: State<'_, AppState>, comparison_id: String, path: String, format: String) -> Result<(), String> {
    let map = state.comparisons.lock().map_err(err)?;
    let stored = map.get(&comparison_id).ok_or("unknown comparison")?;
    let r = &stored.comparison.result;
    let body = match format.as_str() {
        "json" => report::to_json(r),
        "csv" => {
            let csv = report::to_csv(r);
            report::validate_csv(r, &csv)?;
            csv
        }
        other => return Err(format!("unsupported report format {other}")),
    };
    // Atomic write: temp file in the same directory, then rename.
    let target = PathBuf::from(&path);
    let tmp = target.with_extension(format!("{}.tmp", format));
    std::fs::write(&tmp, body).map_err(err)?;
    std::fs::rename(&tmp, &target).map_err(err)?;
    Ok(())
}
