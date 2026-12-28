//! Tauri shell. All comparison logic lives in `plandiff-core`; this layer only
//! marshals requests, runs work off the UI thread, and keeps results in memory.

mod commands;


pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::startup_files,
            commands::inspect_document,
            commands::run_comparison,
            commands::cancel_comparison,
            commands::get_layer,
            commands::set_review,
            commands::export_report,
        ])
        .run(tauri::generate_context!())
        .expect("error while running PlanDiff");
}
