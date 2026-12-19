//! `status.json`: the state of every job, shared between the CLI (writer) and
//! the desktop app (reader) (SPEC.md §4.9).

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind as IoErrorKind;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::fsutil::write_atomic;
use crate::lock::{JobLock, StatusLock};
use crate::paths::AppPaths;
use crate::rclone::Stats;

/// State of a job. Serialized in `snake_case` (`quota_deferred`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Idle,
    Running,
    Ok,
    /// Finished, but some files could not be saved.
    Warning,
    Error,
    Paused,
    /// No network: nothing was attempted, no alarm.
    Offline,
    /// Daily upload limit reached: resumes at the next scheduled run.
    QuotaDeferred,
    /// The run was stopped (signal) or its process disappeared.
    Interrupted,
}

impl RunState {
    /// The same name as in `status.json` (`quota_deferred`...), for messages.
    pub fn as_str(&self) -> &'static str {
        match self {
            RunState::Idle => "idle",
            RunState::Running => "running",
            RunState::Ok => "ok",
            RunState::Warning => "warning",
            RunState::Error => "error",
            RunState::Paused => "paused",
            RunState::Offline => "offline",
            RunState::QuotaDeferred => "quota_deferred",
            RunState::Interrupted => "interrupted",
        }
    }
}

/// Why a run failed, in a form the interface can translate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// Source folder missing, empty or not readable (disk not mounted?).
    SourceUnavailable,
    /// rclone is missing or too old.
    RcloneUnavailable,
    /// The remote does not exist in `rclone.conf`, or the destination is missing.
    RemoteConfig,
    /// The Google token expired or was revoked: "Reconnect".
    TokenExpired,
    /// rclone stopped at the `--max-delete` limit.
    MaxDelete,
    /// Anything else rclone reported.
    Rclone,
    /// A problem in our own code or files (config, state directory...).
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorInfo {
    pub kind: ErrorKind,
    /// Detail for the journal, already stripped of secrets.
    pub message: String,
}

/// At most this many files are listed, so `status.json` stays small even when
/// rclone transfers many files at once.
pub const MAX_ACTIVE_FILES: usize = 5;

/// A file being transferred right now.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveFile {
    /// Path relative to the source folder.
    pub name: String,
    pub bytes: u64,
    /// 0 when rclone does not know the size yet.
    pub size: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub bytes: u64,
    pub total_bytes: u64,
    pub files: u64,
    pub total_files: u64,
    pub speed_bps: u64,
    pub eta_s: Option<u64>,
    /// Files in transfer (a few at most). `default` lets us read a
    /// `status.json` written before this field existed.
    #[serde(default)]
    pub active: Vec<ActiveFile>,
}

impl From<&Stats> for Progress {
    /// Mapping documented in docs/spikes.md §3.1.
    fn from(stats: &Stats) -> Self {
        Progress {
            bytes: stats.bytes,
            total_bytes: stats.total_bytes,
            files: stats.transfers,
            total_files: stats.total_transfers,
            speed_bps: stats.speed as u64,
            eta_s: stats.eta.map(|seconds| seconds as u64),
            active: stats
                .transferring
                .iter()
                .take(MAX_ACTIVE_FILES)
                .map(|file| ActiveFile {
                    name: file.name.clone(),
                    // A negative number means "unknown" for rclone.
                    bytes: file.bytes.max(0) as u64,
                    size: file.size.max(0) as u64,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastResult {
    pub state: RunState,
    pub finished_at: String,
    pub transferred_files: u64,
    pub errors: u64,
}

/// Status of one job. Optional fields are written as `null` when absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobStatus {
    pub state: RunState,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    /// Filled in by the application from the scheduler, never by the CLI.
    pub next_run: Option<String>,
    pub progress: Option<Progress>,
    pub last_result: Option<LastResult>,
    pub last_error: Option<ErrorInfo>,
}

impl Default for JobStatus {
    fn default() -> Self {
        JobStatus {
            state: RunState::Idle,
            started_at: None,
            finished_at: None,
            next_run: None,
            progress: None,
            last_result: None,
            last_error: None,
        }
    }
}

/// The whole file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusFile {
    #[serde(default)]
    pub jobs: BTreeMap<String, JobStatus>,
}

/// Current local time as RFC 3339 with offset, e.g. `2026-12-16T10:17:31+01:00`.
pub fn now_rfc3339() -> String {
    chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
}

/// Reads and updates `status.json`.
pub struct StatusStore<'a> {
    paths: &'a AppPaths,
}

impl<'a> StatusStore<'a> {
    pub fn new(paths: &'a AppPaths) -> Self {
        Self { paths }
    }

    /// Read the file as written. A missing or unreadable file gives an empty
    /// status: the state is a cache of what happened, never a source of truth.
    pub fn read(&self) -> StatusFile {
        let path = self.paths.status_file();
        match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
                tracing::warn!("ignoring unreadable {}: {e}", path.display());
                StatusFile::default()
            }),
            Err(_) => StatusFile::default(),
        }
    }

    /// Like [`read`](Self::read) but a job shown as `running` whose lock is not
    /// held (its process died) is reported as `interrupted`.
    pub fn read_effective(&self) -> Result<StatusFile> {
        let mut file = self.read();
        for (job_id, status) in file.jobs.iter_mut() {
            if status.state == RunState::Running && !JobLock::is_held(self.paths, job_id)? {
                status.state = RunState::Interrupted;
                status.progress = None;
            }
        }
        Ok(file)
    }

    /// Change the status of one job.
    ///
    /// Several `cloudsave-cli` processes can run at the same time (one per
    /// job) and each one rewrites the shared file: without a lock, one update
    /// could erase another. We hold the status lock during
    /// read → modify → write.
    pub fn update(&self, job_id: &str, change: impl FnOnce(&mut JobStatus)) -> Result<()> {
        let _lock = StatusLock::acquire(self.paths)?;
        let mut file = self.read();
        let entry = file.jobs.entry(job_id.to_string()).or_default();
        change(entry);
        let text = serde_json::to_string_pretty(&file).map_err(|e| Error::Io {
            action: "cannot serialize",
            path: self.paths.status_file(),
            source: std::io::Error::new(IoErrorKind::InvalidData, e),
        })?;
        write_atomic(&self.paths.status_file(), text.as_bytes(), 0o644)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn test_paths(dir: &Path) -> AppPaths {
        AppPaths::with_roots(&dir.join("config"), &dir.join("state"))
    }

    #[test]
    fn serializes_states_in_snake_case() {
        let json = serde_json::to_string(&RunState::QuotaDeferred).unwrap();
        assert_eq!(json, "\"quota_deferred\"");
    }

    #[test]
    fn as_str_matches_the_serialized_name() {
        for state in [
            RunState::Idle,
            RunState::Running,
            RunState::Ok,
            RunState::Warning,
            RunState::Error,
            RunState::Paused,
            RunState::Offline,
            RunState::QuotaDeferred,
            RunState::Interrupted,
        ] {
            let json = serde_json::to_string(&state).unwrap();
            assert_eq!(json, format!("\"{}\"", state.as_str()));
        }
    }

    #[test]
    fn matches_the_spec_shape() {
        let mut file = StatusFile::default();
        file.jobs.insert("data".into(), JobStatus::default());
        let value: serde_json::Value = serde_json::to_value(&file).unwrap();
        let job = &value["jobs"]["data"];
        assert_eq!(job["state"], "idle");
        for key in [
            "started_at",
            "finished_at",
            "next_run",
            "progress",
            "last_result",
            "last_error",
        ] {
            assert!(
                job.get(key).is_some_and(|v| v.is_null()),
                "{key} must be null"
            );
        }
    }

    #[test]
    fn progress_maps_the_rclone_stats() {
        let stats = Stats {
            bytes: 10,
            total_bytes: 100,
            transfers: 2,
            total_transfers: 9,
            speed: 2500.7,
            eta: Some(3600.4),
            ..Stats::default()
        };
        let progress = Progress::from(&stats);
        assert_eq!(
            progress,
            Progress {
                bytes: 10,
                total_bytes: 100,
                files: 2,
                total_files: 9,
                speed_bps: 2500,
                eta_s: Some(3600),
                active: Vec::new()
            }
        );
        assert_eq!(Progress::from(&Stats::default()).eta_s, None);
    }

    #[test]
    fn progress_lists_a_few_active_files_and_clamps_unknown_sizes() {
        use crate::rclone::TransferringFile;
        let file = |name: &str, bytes: i64, size: i64| TransferringFile {
            name: name.to_string(),
            bytes,
            size,
        };
        let mut transferring = vec![file("a.bin", 10, -1)];
        for i in 0..10 {
            transferring.push(file(&format!("f{i}"), 1, 2));
        }
        let stats = Stats {
            transferring,
            ..Stats::default()
        };
        let active = Progress::from(&stats).active;
        assert_eq!(active.len(), MAX_ACTIVE_FILES);
        assert_eq!(
            active[0],
            ActiveFile {
                name: "a.bin".into(),
                bytes: 10,
                size: 0
            }
        );
    }

    #[test]
    fn an_old_status_file_without_active_files_still_loads() {
        let old =
            r#"{"bytes":1,"total_bytes":2,"files":0,"total_files":1,"speed_bps":0,"eta_s":null}"#;
        let progress: Progress = serde_json::from_str(old).unwrap();
        assert!(progress.active.is_empty());
    }

    #[test]
    fn update_creates_then_modifies_and_keeps_other_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let store = StatusStore::new(&paths);
        store
            .update("a", |s| {
                s.state = RunState::Ok;
                s.next_run = Some("tomorrow".into());
            })
            .unwrap();
        store.update("b", |s| s.state = RunState::Running).unwrap();
        store.update("a", |s| s.state = RunState::Warning).unwrap();

        let file = store.read();
        assert_eq!(file.jobs["a"].state, RunState::Warning);
        assert_eq!(
            file.jobs["a"].next_run.as_deref(),
            Some("tomorrow"),
            "fields not touched by the update are preserved"
        );
        assert_eq!(file.jobs["b"].state, RunState::Running);
    }

    #[test]
    fn concurrent_updates_do_not_lose_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        std::thread::scope(|scope| {
            for worker in 0..8 {
                let paths = &paths;
                scope.spawn(move || {
                    // Each thread opens its own lock file handle, like separate processes.
                    for round in 0..10 {
                        let id = format!("job-{worker}");
                        StatusStore::new(paths)
                            .update(&id, |s| {
                                s.progress = Some(Progress {
                                    files: round,
                                    ..Progress::default()
                                })
                            })
                            .unwrap();
                    }
                });
            }
        });
        let file = StatusStore::new(&paths).read();
        assert_eq!(file.jobs.len(), 8, "every job must still be there");
        assert!(file
            .jobs
            .values()
            .all(|s| s.progress.as_ref().is_some_and(|p| p.files == 9)));
    }

    #[test]
    fn a_corrupt_file_reads_as_empty_instead_of_failing() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        fs::create_dir_all(paths.state_dir()).unwrap();
        fs::write(paths.status_file(), "{ not json").unwrap();
        assert!(StatusStore::new(&paths).read().jobs.is_empty());
        // ... and the next update repairs it.
        StatusStore::new(&paths)
            .update("a", |s| s.state = RunState::Ok)
            .unwrap();
        assert_eq!(
            StatusStore::new(&paths).read().jobs["a"].state,
            RunState::Ok
        );
    }

    #[test]
    fn running_without_a_live_process_is_reported_as_interrupted() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let store = StatusStore::new(&paths);
        store
            .update("dead", |s| s.state = RunState::Running)
            .unwrap();
        store
            .update("alive", |s| s.state = RunState::Running)
            .unwrap();
        let _held = JobLock::try_acquire(&paths, "alive").unwrap().unwrap();

        let file = store.read_effective().unwrap();
        assert_eq!(file.jobs["dead"].state, RunState::Interrupted);
        assert_eq!(file.jobs["alive"].state, RunState::Running);
    }
}
