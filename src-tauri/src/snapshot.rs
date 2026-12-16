//! The picture of the world sent to the window and used by the tray icon.
//!
//! Built from files only (`config.toml`, `status.json`, the autostart entry)
//! and from the scheduler for the next run times: the application keeps no
//! state of its own, so it can be closed and reopened at any time.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use cloudsave_core::auth::{list_remotes, RemoteInfo};
use cloudsave_core::autostart;
use cloudsave_core::config::{Config, Language};
use cloudsave_core::overview::{IconKind, Overview};
use cloudsave_core::paths::AppPaths;
use cloudsave_core::scheduler::{Scheduler, SystemdScheduler};
use cloudsave_core::status::StatusStore;
use serde::Serialize;

/// Everything the window and the tray need at one moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub language: Language,
    pub autostart: bool,
    /// Remotes known to our `rclone.conf` (name and type only).
    pub remotes: Vec<RemoteInfo>,
    pub overview: Overview,
    /// Set when `config.toml` cannot be read; the window shows the message.
    pub config_error: Option<String>,
}

/// How long a next run time is trusted. Asking systemd costs one process per
/// job, and the value only changes when a run happens or the schedule is edited.
const NEXT_RUN_TTL: Duration = Duration::from_secs(60);

/// Next run time of each job id (`None` = not scheduled), and when it was read.
struct NextRunCache {
    taken: Instant,
    by_job: HashMap<String, Option<String>>,
}

pub struct SnapshotBuilder {
    paths: AppPaths,
    app_path: PathBuf,
    cli_path: PathBuf,
    next_runs: Mutex<Option<NextRunCache>>,
}

impl SnapshotBuilder {
    pub fn new(paths: AppPaths, app_path: PathBuf, cli_path: PathBuf) -> Self {
        Self {
            paths,
            app_path,
            cli_path,
            next_runs: Mutex::new(None),
        }
    }

    pub fn build(&self) -> Snapshot {
        let (config, config_error) = match Config::load_or_default(&self.paths) {
            Ok(config) => (config, None),
            Err(error) => (Config::default(), Some(error.to_string())),
        };
        let store = StatusStore::new(&self.paths);
        let status = store.read_effective().unwrap_or_else(|error| {
            tracing::warn!("cannot check running jobs: {error}");
            store.read()
        });

        let mut overview = Overview::build(&config, &status);
        if config_error.is_some() {
            overview.icon = IconKind::Error;
        }
        self.fill_next_runs(&mut overview);

        Snapshot {
            language: config.settings.language,
            autostart: autostart::is_enabled(&self.paths),
            remotes: list_remotes(&self.paths),
            overview,
            config_error,
        }
    }

    fn fill_next_runs(&self, overview: &mut Overview) {
        // A poisoned lock only means another thread panicked while holding
        // it; the cache is still usable data, so we take it anyway.
        let mut cache = self.next_runs.lock().unwrap_or_else(|e| e.into_inner());

        let fresh = cache.as_ref().is_some_and(|cached| {
            cached.taken.elapsed() < NEXT_RUN_TTL
                && overview
                    .jobs
                    .iter()
                    .all(|j| cached.by_job.contains_key(&j.id))
        });
        if !fresh {
            // Built here, not stored: the scheduler holds a `Box<dyn Systemctl>`
            // that cannot be shared between threads, and creating it is free.
            let scheduler = SystemdScheduler::new(&self.paths, self.cli_path.clone());
            let known = overview
                .jobs
                .iter()
                .map(|job| {
                    let next = scheduler
                        .timer_info(&job.id)
                        .ok()
                        .filter(|info| info.active)
                        .and_then(|info| info.next_run);
                    (job.id.clone(), next)
                })
                .collect();
            *cache = Some(NextRunCache {
                taken: Instant::now(),
                by_job: known,
            });
        }
        if let Some(cached) = cache.as_ref() {
            for job in overview.jobs.iter_mut() {
                job.next_run = cached.by_job.get(&job.id).cloned().flatten();
            }
        }
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn app_path(&self) -> &PathBuf {
        &self.app_path
    }
}
