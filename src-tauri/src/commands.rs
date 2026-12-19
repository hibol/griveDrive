//! Commands the window can call (`invoke`). Each one only reads, changes a
//! setting, or starts the command-line program: the backup logic is in
//! `cloudsave-core`. Anything that can take time (rclone, disk walks) runs on
//! a worker thread through [`blocking`], so the window never freezes.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use cloudsave_core::auth::{self, AuthorizeOptions, ConnectionStatus, OAuthClient};
use cloudsave_core::browse::{self, SizeEstimate, SourceDir};
use cloudsave_core::config::{Config, Language};
use cloudsave_core::jobs::{Exclude, Job};
use cloudsave_core::journal::{self, RunDetail, RunRecord};
use cloudsave_core::preview::{self, Preview};
use cloudsave_core::rclone::{PathLocator, Rclone};
use cloudsave_core::scheduler::SystemdScheduler;
use cloudsave_core::setup::{self, RcloneInfo};
use cloudsave_core::{autostart, launcher, manage, Error};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::api_error::{blocking, ApiError, ApiResult};
use crate::snapshot::Snapshot;
use crate::state::{refresh, AppState};

/// How long one folder size may take before we show "at least".
const SIZE_BUDGET: Duration = Duration::from_secs(20);
/// The most runs the journal lists.
const JOURNAL_LIMIT: usize = 200;

// ---------------------------------------------------------------- overview

#[tauri::command]
pub async fn get_snapshot(state: State<'_, AppState>) -> ApiResult<Snapshot> {
    // Asking systemd can take a moment: `async` commands do not run on the
    // window's thread, so it stays responsive.
    Ok(state.builder.build())
}

#[tauri::command]
pub fn take_pending_view(state: State<AppState>) -> Option<String> {
    state
        .pending_view
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

// ---------------------------------------------------------------- settings

#[tauri::command]
pub fn set_language(app: AppHandle, state: State<AppState>, language: Language) -> ApiResult<()> {
    // Read, change one field, write back. The whole file is rewritten, so
    // comments typed by hand in config.toml are lost (documented limitation).
    let mut config = Config::load_or_default(state.paths())?;
    config.settings.language = language;
    config.save(state.paths())?;
    refresh(&app);
    Ok(())
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, state: State<AppState>, enabled: bool) -> ApiResult<()> {
    autostart::set_enabled(state.paths(), state.builder.app_path(), enabled)?;
    refresh(&app);
    Ok(())
}

/// `None` or an empty text removes the setting (rclone is then looked up in the `PATH`).
#[tauri::command]
pub fn set_rclone_path(
    app: AppHandle,
    state: State<AppState>,
    path: Option<String>,
) -> ApiResult<RcloneInfo> {
    let mut config = Config::load_or_default(state.paths())?;
    config.settings.rclone_path = path
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    config.save(state.paths())?;
    refresh(&app);
    Ok(setup::rclone_info(config.settings.rclone_path))
}

#[derive(Serialize)]
pub struct RcloneSettings {
    pub info: RcloneInfo,
    /// The path typed in the settings, if any.
    pub configured_path: Option<PathBuf>,
}

#[tauri::command]
pub async fn get_rclone_settings(state: State<'_, AppState>) -> ApiResult<RcloneSettings> {
    let paths = state.paths().clone();
    blocking(move || {
        let configured_path = Config::load_or_default(&paths)?.settings.rclone_path;
        Ok(RcloneSettings {
            info: setup::rclone_info(configured_path.clone()),
            configured_path,
        })
    })
    .await
}

// -------------------------------------------------------------------- jobs

#[tauri::command]
pub fn get_job(state: State<AppState>, job_id: String) -> ApiResult<Job> {
    let config = Config::load_or_default(state.paths())?;
    config
        .job(&job_id)
        .cloned()
        .ok_or_else(|| Error::UnknownJob(job_id).into())
}

/// A blank job with the safe defaults (exclusions, schedule, `copy` mode).
/// `id` and `name` are empty: the window fills them in; `save_job` makes the id.
#[tauri::command]
pub fn new_job(state: State<AppState>) -> Job {
    let remote = auth::list_remotes(state.paths())
        .into_iter()
        .find(|r| r.kind == "drive")
        .map(|r| r.name)
        .unwrap_or_else(|| "gdrive".to_string());
    Job::template(&remote)
}

#[tauri::command]
pub async fn save_job(
    app: AppHandle,
    state: State<'_, AppState>,
    job: Job,
) -> ApiResult<manage::SavedJob> {
    let paths = state.paths().clone();
    let cli_path = state.cli_path.clone();
    let saved = blocking(move || {
        let scheduler = SystemdScheduler::new(&paths, cli_path);
        manage::save_job(&paths, &scheduler, job)
    })
    .await;
    refresh(&app);
    saved
}

#[tauri::command]
pub async fn delete_job(
    app: AppHandle,
    state: State<'_, AppState>,
    job_id: String,
) -> ApiResult<()> {
    let paths = state.paths().clone();
    let cli_path = state.cli_path.clone();
    let result = blocking(move || {
        let scheduler = SystemdScheduler::new(&paths, cli_path);
        manage::delete_job(&paths, &scheduler, &job_id)
    })
    .await;
    refresh(&app);
    result
}

#[tauri::command]
pub fn set_job_paused(
    app: AppHandle,
    state: State<AppState>,
    job_id: String,
    paused: bool,
) -> ApiResult<()> {
    manage::set_paused(state.paths(), &job_id, paused)?;
    refresh(&app);
    Ok(())
}

#[tauri::command]
pub fn run_job_now(state: State<AppState>, job_id: String) -> ApiResult<()> {
    // Only start jobs that exist: the id ends up as an argument of the CLI.
    let config = Config::load_or_default(state.paths())?;
    if config.job(&job_id).is_none() {
        return Err(Error::UnknownJob(job_id).into());
    }
    launcher::spawn_run(&state.cli_path, &job_id)?;
    Ok(())
}

/// Ask the running backup of a job to stop (nothing is deleted; the next run
/// carries on). Waits at most a few seconds, hence `async`.
#[tauri::command]
pub async fn stop_job(state: State<'_, AppState>, job_id: String) -> ApiResult<()> {
    let paths = state.paths().clone();
    blocking(move || {
        cloudsave_core::stop::stop_job(&paths, &job_id)?;
        Ok(())
    })
    .await
}

/// The preview (`--dry-run`) of a job, saved or not.
#[tauri::command]
pub async fn preview_job(state: State<'_, AppState>, job: Job) -> ApiResult<Preview> {
    let paths = state.paths().clone();
    blocking(move || {
        let rclone_path = Config::load_or_default(&paths)?.settings.rclone_path;
        // A job still being created has no id yet; the preview needs one.
        let job = manage::with_provisional_id(&paths, &job);
        preview::run_preview(&paths, rclone_path, &job)
    })
    .await
}

/// The rclone command of a job, for the read-only "Advanced" panel.
#[tauri::command]
pub fn job_command(state: State<AppState>, job: Job) -> String {
    let job = manage::with_provisional_id(state.paths(), &job);
    preview::command_line(state.paths(), &job)
}

// ----------------------------------------------------------------- folders

#[tauri::command]
pub fn home_dir() -> String {
    std::env::var("HOME").unwrap_or_else(|_| "/".to_string())
}

/// Sub-folders of an absolute local folder (the source picker).
#[tauri::command]
pub async fn list_local_dirs(path: String) -> ApiResult<Vec<String>> {
    blocking(move || {
        let dir = PathBuf::from(&path);
        if !dir.is_absolute() {
            return Err(Error::InvalidPath(format!(
                "{path:?} is not an absolute path"
            )));
        }
        browse::list_dirs(&dir)
    })
    .await
}

/// Sub-folders inside the source, for the exclusion tree.
#[tauri::command]
pub async fn list_source_dirs(
    source: String,
    relative: String,
    exclude: Exclude,
) -> ApiResult<Vec<SourceDir>> {
    blocking(move || browse::list_source_dirs(&PathBuf::from(source), &relative, &exclude)).await
}

/// Estimated size of a folder of the source (never more than `SIZE_BUDGET`).
#[tauri::command]
pub async fn dir_size(source: String, relative: String) -> ApiResult<SizeEstimate> {
    blocking(move || {
        let dir = browse::resolve_relative(&PathBuf::from(source), &relative)?;
        Ok(browse::dir_size(&dir, &AtomicBool::new(false), SIZE_BUDGET))
    })
    .await
}

/// Folders of a remote (the destination picker).
#[tauri::command]
pub async fn list_remote_dirs(
    state: State<'_, AppState>,
    remote: String,
    path: String,
) -> ApiResult<Vec<String>> {
    let paths = state.paths().clone();
    blocking(move || {
        let rclone = detect_rclone(&paths)?;
        browse::list_remote_dirs(&rclone, &paths, &remote, &path)
    })
    .await
}

fn detect_rclone(paths: &cloudsave_core::paths::AppPaths) -> Result<Rclone, Error> {
    let configured = Config::load_or_default(paths)?.settings.rclone_path;
    Rclone::detect(&PathLocator::from_env(configured))
}

// ----------------------------------------------------------------- journal

#[tauri::command]
pub async fn list_runs(
    state: State<'_, AppState>,
    job_id: Option<String>,
) -> ApiResult<Vec<RunRecord>> {
    let paths = state.paths().clone();
    blocking(move || Ok(journal::list_runs(&paths, job_id.as_deref(), JOURNAL_LIMIT))).await
}

#[tauri::command]
pub async fn run_detail(
    state: State<'_, AppState>,
    job_id: String,
    started_at: String,
) -> ApiResult<Option<RunDetail>> {
    let paths = state.paths().clone();
    blocking(move || Ok(journal::run_detail(&paths, &job_id, &started_at))).await
}

// ------------------------------------------------------------------ Google

/// What the person typed to identify their OAuth client. All optional: with
/// none of them, the client already stored for the remote is reused.
#[derive(Deserialize)]
pub struct ClientInput {
    /// The content of the `client_secret_*.json` file from Google.
    pub json: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

#[derive(Clone, Serialize)]
struct ConnectUrl {
    url: String,
}

#[derive(Clone, Serialize)]
struct ConnectFinished {
    /// `connected`, `token_expired`, `failed` or `cancelled`.
    result: &'static str,
    message: Option<String>,
}

/// Does the stored token still work? (`rclone about`: needs the network.)
#[tauri::command]
pub async fn check_connection(state: State<'_, AppState>, remote: String) -> ApiResult<String> {
    let paths = state.paths().clone();
    blocking(move || {
        let rclone = detect_rclone(&paths)?;
        Ok(match auth::check_connection(&rclone, &paths, &remote)? {
            ConnectionStatus::Connected => "connected".to_string(),
            ConnectionStatus::TokenExpired => "token_expired".to_string(),
            ConnectionStatus::Failed(message) => format!("failed: {message}"),
        })
    })
    .await
}

/// Start the Google sign-in in the background. The window follows it with the
/// events `connect-url` (the browser is opened for the person) and
/// `connect-finished`.
#[tauri::command]
pub fn start_connect(
    app: AppHandle,
    state: State<AppState>,
    remote: String,
    client: Option<ClientInput>,
) -> ApiResult<()> {
    let paths = state.paths().clone();
    // Never overwrite a remote that is not a Google Drive one.
    if let Some(existing) = auth::list_remotes(&paths)
        .into_iter()
        .find(|r| r.name == remote)
    {
        if existing.kind != "drive" {
            return Err(ApiError::new(format!(
                "'{remote}' already exists and is not a Google Drive account"
            )));
        }
    }
    let client = resolve_client(&paths, &remote, client)?;
    let rclone = detect_rclone(&paths)?;

    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut slot = state
            .connect_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err(ApiError::new("a sign-in is already in progress"));
        }
        *slot = Some(Arc::clone(&cancel));
    }

    std::thread::spawn(move || {
        let options = AuthorizeOptions {
            cancel: Arc::clone(&cancel),
            ..AuthorizeOptions::default()
        };
        let url_app = app.clone();
        let mut on_url = move |url: &str| {
            if let Err(error) = launcher::open_local_url(url) {
                tracing::warn!("cannot open the browser: {error}");
            }
            let _ = url_app.emit(
                "connect-url",
                ConnectUrl {
                    url: url.to_string(),
                },
            );
        };
        let outcome = auth::connect(&rclone, &paths, &remote, &client, &options, &mut on_url);

        let finished = match outcome {
            Ok(ConnectionStatus::Connected) => ConnectFinished {
                result: "connected",
                message: None,
            },
            Ok(ConnectionStatus::TokenExpired) => ConnectFinished {
                result: "token_expired",
                message: None,
            },
            Ok(ConnectionStatus::Failed(message)) => ConnectFinished {
                result: "failed",
                message: Some(message),
            },
            Err(_) if cancel.load(Ordering::Relaxed) => ConnectFinished {
                result: "cancelled",
                message: None,
            },
            Err(error) => ConnectFinished {
                result: "failed",
                message: Some(error.to_string()),
            },
        };
        let state = tauri::Manager::state::<AppState>(&app);
        *state
            .connect_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        refresh(&app); // the remote list changed
        let _ = app.emit("connect-finished", finished);
    });
    Ok(())
}

#[tauri::command]
pub fn cancel_connect(state: State<AppState>) {
    let slot = state
        .connect_cancel
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    tracing::info!("sign-in cancel requested (in progress: {})", slot.is_some());
    if let Some(cancel) = slot.as_ref() {
        cancel.store(true, Ordering::Relaxed);
    }
}

/// The client typed by the person, or else the one stored for the remote.
fn resolve_client(
    paths: &cloudsave_core::paths::AppPaths,
    remote: &str,
    input: Option<ClientInput>,
) -> ApiResult<OAuthClient> {
    if let Some(input) = input {
        let non_empty = |text: Option<String>| text.filter(|t| !t.trim().is_empty());
        if let Some(json) = non_empty(input.json) {
            return Ok(OAuthClient::from_google_json(&json)?);
        }
        if let (Some(client_id), Some(client_secret)) =
            (non_empty(input.client_id), non_empty(input.client_secret))
        {
            return Ok(OAuthClient {
                client_id: client_id.trim().to_string(),
                client_secret: client_secret.trim().to_string(),
            });
        }
    }
    auth::read_client(paths, remote)
        .ok_or_else(|| ApiError::new("no OAuth client is known for this account: paste it first"))
}
