//! Stopping a backup that is running ("Stop" button, `cloudsave-cli stop`).
//!
//! The run of a job is a `cloudsave-cli` process that owns an rclone child.
//! We do not touch the CLI: we ask *rclone* to end (SIGTERM, the normal "please
//! stop" signal). rclone then exits, the CLI sees it, and records the state
//! `interrupted` by itself, exactly as if the run had been cut by anything
//! else. Nothing is deleted: what was already sent stays on Drive, and the next
//! run carries on from there (rclone skips files that are already up to date).
//!
//! Pausing a job is a different thing: it only stops *future* runs.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::lock::JobLock;
use crate::paths::AppPaths;

/// What `stop_job` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopResult {
    /// No run of this job is alive: nothing to do.
    NotRunning,
    /// rclone was asked to stop; it ends within a few seconds.
    Requested,
}

/// How long we wait for rclone to be started when a run has just begun (the
/// CLI checks the source and the network first).
const START_WAIT: Duration = Duration::from_secs(10);

/// Ask the run of `job_id` to stop, if there is one.
pub fn stop_job(paths: &AppPaths, job_id: &str) -> Result<StopResult> {
    let started = Instant::now();
    loop {
        if !JobLock::is_held(paths, job_id)? {
            return Ok(StopResult::NotRunning);
        }
        if let Some(pid) = JobLock::running_pid(paths, job_id)? {
            send_terminate(pid)?;
            return Ok(StopResult::Requested);
        }
        // The run exists but rclone is not started yet: wait a little.
        if started.elapsed() > START_WAIT {
            return Err(Error::Stop(
                "the backup is still starting, try again in a moment".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Send SIGTERM with the `kill` command. The number comes from the lock file
/// written by our own CLI, and it is passed as one argument: there is no shell.
/// (Using the system command spares us a dependency just for one signal.)
fn send_terminate(pid: u32) -> Result<()> {
    let status = Command::new("kill")
        .arg("-s")
        .arg("TERM")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| Error::Stop(format!("cannot run the 'kill' command: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        // Most likely rclone ended by itself a moment ago.
        Err(Error::Stop("the process could not be signalled".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_to_stop_when_no_run_is_alive() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::with_roots(&dir.path().join("config"), &dir.path().join("state"));
        assert_eq!(stop_job(&paths, "data").unwrap(), StopResult::NotRunning);
    }

    #[test]
    fn the_process_number_is_only_given_out_while_the_run_is_alive() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::with_roots(&dir.path().join("config"), &dir.path().join("state"));
        let lock = JobLock::try_acquire(&paths, "data").unwrap().unwrap();
        // Run alive, rclone not started yet: no number.
        assert_eq!(JobLock::running_pid(&paths, "data").unwrap(), None);
        lock.record_pid(4242);
        assert_eq!(JobLock::running_pid(&paths, "data").unwrap(), Some(4242));
        lock.clear_pid();
        assert_eq!(JobLock::running_pid(&paths, "data").unwrap(), None);
        lock.record_pid(4242);
        drop(lock);
        // The run is over: the old number is not trusted, and the next run
        // starts from an empty file.
        assert_eq!(JobLock::running_pid(&paths, "data").unwrap(), None);
        let next = JobLock::try_acquire(&paths, "data").unwrap().unwrap();
        assert_eq!(JobLock::running_pid(&paths, "data").unwrap(), None);
        drop(next);
    }
}
