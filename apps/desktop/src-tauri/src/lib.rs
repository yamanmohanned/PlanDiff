//! Tauri shell. Comparison logic lives in `plandiff-core` and the project file
//! in `plandiff-project`; this layer marshals requests, runs work off the UI
//! thread, and holds the open project in memory.

mod commands;

use tauri::{Emitter, Manager};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::AppState::default())
        .on_window_event(|window, event| {
            // Never lose review work silently: ask the UI first when changes are unsaved.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.state::<commands::AppState>().unsaved() {
                    api.prevent_close();
                    let _ = window.emit("close-requested", ());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::startup_files,
            commands::inspect_document,
            commands::run_comparison,
            commands::cancel_comparison,
            commands::get_layer,
            commands::set_review,
            commands::export_report,
            commands::project_info,
            commands::new_project,
            commands::edit_project,
            commands::save_project,
            commands::open_project,
            commands::load_evidence,
            commands::rerun_comparison,
            commands::comparison_layers,
            commands::match_sheets,
            commands::autosave,
            commands::list_recovery,
            commands::restore_recovery,
            commands::discard_recovery,
            commands::discard_unsaved,
            commands::has_unsaved,
            commands::quit,
        ])
        .run(tauri::generate_context!())
        .expect("error while running PlanDiff");
}
