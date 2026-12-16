//! Notices changes of `status.json` and `config.toml` so the tray and the
//! window follow what the command-line program does, without polling hard.

use std::ffi::OsStr;
use std::sync::mpsc;
use std::time::Duration;

use cloudsave_core::paths::AppPaths;
use notify::{RecursiveMode, Watcher};
use tauri::AppHandle;

use crate::state::refresh;

/// Even without any file event, look again from time to time: a backup whose
/// process died leaves `status.json` untouched, and only its released lock
/// shows it (`StatusStore::read_effective`).
const IDLE_REFRESH: Duration = Duration::from_secs(10);

/// Events come in bursts (a write is several events): wait a moment, then
/// refresh once.
const DEBOUNCE: Duration = Duration::from_millis(200);

pub fn start(app: AppHandle, paths: &AppPaths) -> Result<(), Box<dyn std::error::Error>> {
    let (sender, receiver) = mpsc::channel::<()>();

    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event {
            // Only our two files matter. Reacting to everything would loop:
            // refreshing opens the lock files, which the watcher reports.
            let relevant = event.paths.iter().any(|path| {
                matches!(
                    path.file_name().and_then(OsStr::to_str),
                    Some("status.json" | "config.toml")
                )
            });
            if relevant {
                let _ = sender.send(());
            }
        }
    })?;

    // We watch the folders, not the files: both files are replaced by a
    // rename (atomic write), which a watch on the old file would miss.
    std::fs::create_dir_all(paths.config_dir())?;
    std::fs::create_dir_all(paths.state_dir())?;
    watcher.watch(paths.config_dir(), RecursiveMode::NonRecursive)?;
    watcher.watch(paths.state_dir(), RecursiveMode::NonRecursive)?;

    std::thread::spawn(move || {
        // The watcher stops when dropped: keep it alive as long as the thread.
        let _watcher = watcher;
        loop {
            match receiver.recv_timeout(IDLE_REFRESH) {
                Ok(()) => {
                    std::thread::sleep(DEBOUNCE);
                    while receiver.try_recv().is_ok() {}
                    refresh(&app);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => refresh(&app),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    Ok(())
}
