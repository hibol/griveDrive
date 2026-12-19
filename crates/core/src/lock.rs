//! Per-job lock: only one run of a job at a time (SPEC.md §4.5, step 1).
//!
//! We use `flock`, a lock the operating system attaches to an open file. It has
//! one very useful property: when the process dies for any reason (crash,
//! SIGKILL, power cut) the system releases the lock. So "the lock is held"
//! really means "a process is alive and running this job".
//!
//! One subtlety: a `flock` belongs to the *open file*, and a `fork` duplicates
//! it. If a multi-threaded program forks at the wrong moment, the child keeps
//! the lock alive for the few milliseconds before it runs `exec` (which closes
//! our file, because Rust opens files "close on exec"). The CLI is not
//! affected: it is single-threaded and starts rclone after taking the lock.
//! Multi-threaded tests are, so they wait briefly instead of checking once.

use std::fs::{File, OpenOptions, TryLockError};
use std::os::unix::fs::FileExt;
use std::path::Path;

use crate::error::{Error, Result};
use crate::paths::AppPaths;

/// Holding this value means holding the lock; dropping it releases the lock.
#[derive(Debug)]
pub struct JobLock {
    // The lock lives as long as this file stays open. We also write into it
    // the number of the rclone process of the run (see `record_pid`).
    file: File,
}

impl JobLock {
    /// Take the lock of a job. `Ok(None)` means another run already holds it.
    pub fn try_acquire(paths: &AppPaths, job_id: &str) -> Result<Option<JobLock>> {
        let path = paths.job_lock_file(job_id);
        let file = open_lock_file(&path)?;
        match file.try_lock() {
            Ok(()) => {
                // Whatever an earlier run left in the file is outdated.
                let lock = JobLock { file };
                lock.clear_pid();
                Ok(Some(lock))
            }
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(source)) => Err(Error::Io {
                action: "cannot lock",
                path,
                source,
            }),
        }
    }

    /// Write the process number of rclone into the lock file, so that the
    /// application can ask rclone to stop (`stop.rs`). Best effort: failing
    /// to write it only means that "Stop" cannot work for this run.
    pub fn record_pid(&self, pid: u32) {
        let text = pid.to_string();
        let written = self
            .file
            .set_len(0)
            .and_then(|()| self.file.write_all_at(text.as_bytes(), 0));
        if let Err(e) = written {
            tracing::warn!("cannot record the rclone process number: {e}");
        }
    }

    /// Forget the recorded process number (rclone is gone).
    pub fn clear_pid(&self) {
        if let Err(e) = self.file.set_len(0) {
            tracing::warn!("cannot clear the rclone process number: {e}");
        }
    }

    /// The rclone process of the run in progress. `None` when no run is alive,
    /// or when it has not started rclone yet. Only a *held* lock is trusted:
    /// the number left by a dead run would be outdated (and could belong to
    /// an unrelated process by now).
    pub fn running_pid(paths: &AppPaths, job_id: &str) -> Result<Option<u32>> {
        if !Self::is_held(paths, job_id)? {
            return Ok(None);
        }
        let path = paths.job_lock_file(job_id);
        let text = std::fs::read_to_string(&path).map_err(|source| Error::Io {
            action: "cannot read",
            path,
            source,
        })?;
        Ok(text.trim().parse().ok())
    }

    /// Is a run of this job alive right now?
    pub fn is_held(paths: &AppPaths, job_id: &str) -> Result<bool> {
        // If we manage to take the lock, nobody had it: release it at once
        // (the temporary `JobLock` is dropped at the end of the statement).
        Ok(Self::try_acquire(paths, job_id)?.is_none())
    }
}

/// Exclusive lock on `status.json` while it is being updated. Blocking: the
/// critical section is a few milliseconds long.
#[derive(Debug)]
pub struct StatusLock {
    _file: File,
}

impl StatusLock {
    pub fn acquire(paths: &AppPaths) -> Result<StatusLock> {
        let path = paths.status_lock_file();
        let file = open_lock_file(&path)?;
        file.lock().map_err(|source| Error::Io {
            action: "cannot lock",
            path,
            source,
        })?;
        Ok(StatusLock { _file: file })
    }
}

fn open_lock_file(path: &Path) -> Result<File> {
    let io_err = |action, source| Error::Io {
        action,
        path: path.to_path_buf(),
        source,
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| io_err("cannot create folder for", e))?;
    }
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(|e| io_err("cannot open", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_paths(dir: &Path) -> AppPaths {
        AppPaths::with_roots(&dir.join("config"), &dir.join("state"))
    }

    #[test]
    fn a_second_run_of_the_same_job_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let first = JobLock::try_acquire(&paths, "data").unwrap();
        assert!(first.is_some());
        assert!(JobLock::try_acquire(&paths, "data").unwrap().is_none());
        assert!(JobLock::is_held(&paths, "data").unwrap());
    }

    #[test]
    fn different_jobs_do_not_block_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let _a = JobLock::try_acquire(&paths, "a").unwrap().unwrap();
        assert!(JobLock::try_acquire(&paths, "b").unwrap().is_some());
    }

    #[test]
    fn the_lock_is_released_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let lock = JobLock::try_acquire(&paths, "data").unwrap().unwrap();
        drop(lock);
        // See the module comment: a concurrent fork can delay the release.
        let mut released = false;
        for _ in 0..100 {
            if !JobLock::is_held(&paths, "data").unwrap() {
                released = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(released, "the lock was not released after drop");
    }
}
