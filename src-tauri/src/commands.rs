//! Commands the window can call (`invoke`). Each one only changes a setting or
//! starts the command-line program: the backup logic is in `cloudsave-core`.
//! Errors are returned as text, which is what the window can show.

use cloudsave_core::autostart;
use cloudsave_core::config::{Config, Language};
use cloudsave_core::launcher;
use tauri::{AppHandle, State};

use crate::snapshot::Snapshot;
use crate::state::{refresh, AppState};

#[tauri::command]
pub fn get_snapshot(state: State<AppState>) -> Snapshot {
    state.builder.build()
}

#[tauri::command]
pub fn set_language(
    app: AppHandle,
    state: State<AppState>,
    language: Language,
) -> Result<(), String> {
    // Read, change one field, write back. The whole file is rewritten, so
    // comments typed by hand in config.toml are lost (documented limitation).
    let paths = state.builder.paths();
    let mut config = Config::load_or_default(paths).map_err(|e| e.to_string())?;
    config.settings.language = language;
    config.save(paths).map_err(|e| e.to_string())?;
    refresh(&app);
    Ok(())
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, state: State<AppState>, enabled: bool) -> Result<(), String> {
    autostart::set_enabled(state.builder.paths(), state.builder.app_path(), enabled)
        .map_err(|e| e.to_string())?;
    refresh(&app);
    Ok(())
}

#[tauri::command]
pub fn run_job_now(state: State<AppState>, job_id: String) -> Result<(), String> {
    // Only start jobs that exist: the id ends up as an argument of the CLI.
    let snapshot = state.builder.build();
    if !snapshot.overview.jobs.iter().any(|job| job.id == job_id) {
        return Err(format!("unknown job '{job_id}'"));
    }
    launcher::spawn_run(&state.cli_path, &job_id).map_err(|e| e.to_string())
}
