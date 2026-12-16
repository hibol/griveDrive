//! Shared state of the application and the single "something changed" step.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use cloudsave_core::launcher;
use cloudsave_core::paths::AppPaths;
use cloudsave_core::status::RunState;
use tauri::{AppHandle, Emitter, Manager};

use crate::snapshot::{Snapshot, SnapshotBuilder};
use crate::tray;

/// Name of the event the window listens to.
pub const SNAPSHOT_EVENT: &str = "snapshot-changed";
/// Sent to an already open window to switch screen (tray "Journal").
pub const NAVIGATE_EVENT: &str = "navigate";

pub struct AppState {
    pub builder: SnapshotBuilder,
    /// The `cloudsave-cli` program, next to this one.
    pub cli_path: PathBuf,
    /// The last snapshot sent out, to skip refreshes that change nothing.
    last: Mutex<Option<Snapshot>>,
    /// Set while a Google sign-in is in progress; `true` cancels it.
    pub connect_cancel: Mutex<Option<Arc<AtomicBool>>>,
    /// The screen the window should open on (set by the tray menu, read once
    /// by the window when it starts or by the "navigate" event).
    pub pending_view: Mutex<Option<String>>,
}

impl AppState {
    pub fn new(paths: AppPaths, app_path: PathBuf) -> Self {
        let cli_path = launcher::cli_path_next_to(&app_path);
        Self {
            builder: SnapshotBuilder::new(paths, app_path, cli_path.clone()),
            cli_path,
            last: Mutex::new(None),
            connect_cancel: Mutex::new(None),
            pending_view: Mutex::new(None),
        }
    }

    pub fn paths(&self) -> &AppPaths {
        self.builder.paths()
    }

    /// Start `cloudsave-cli run` for every job that is active and not already
    /// running. A job that is running would only answer "already running".
    pub fn start_all_backups(&self, snapshot: &Snapshot) {
        for job in &snapshot.overview.jobs {
            if job.enabled && !job.paused && job.state != RunState::Running {
                if let Err(error) = launcher::spawn_run(&self.cli_path, &job.id) {
                    tracing::error!("{error}");
                }
            }
        }
    }
}

/// Re-read everything and, if something changed, update the tray and tell the
/// window. Called by the file watcher and after every command that changes
/// something. Safe to call from any thread.
pub fn refresh(app: &AppHandle) {
    let state = app.state::<AppState>();
    let snapshot = state.builder.build();

    let changed = {
        // See `SnapshotBuilder::fill_next_runs` for why a poisoned lock is accepted.
        let mut last = state.last.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&snapshot) {
            false
        } else {
            *last = Some(snapshot.clone());
            true
        }
    };
    if changed {
        tray::update(app, &snapshot);
        if let Err(error) = app.emit(SNAPSHOT_EVENT, &snapshot) {
            tracing::warn!("cannot notify the window: {error}");
        }
    }
}
