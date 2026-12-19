//! Running one job from start to finish (SPEC.md §4.5).
//!
//! This is the only place that starts rclone. The CLI and the desktop app both
//! call [`run_job`]; neither contains backup logic of its own.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::error::{Error, Result};
use crate::filters::build_filter_file;
use crate::fsutil::write_atomic;
use crate::jobs::Job;
use crate::lock::JobLock;
use crate::network::{MeteredCheck, NetworkCheck};
use crate::outcome::{classify, Outcome, RunSummary};
use crate::paths::AppPaths;
use crate::rclone::{build_args, parse_line, LogEvent, Rclone, RcloneLocator, RunKind};
use crate::runlog::{rotate, RunLog};
use crate::status::{
    now_rfc3339, ErrorInfo, ErrorKind, LastResult, Progress, RunState, StatusStore,
};

/// What a run needs from the outside world. Trait objects (`&dyn ...`) let
/// tests replace the network and the rclone lookup.
pub struct RunContext<'a> {
    pub paths: &'a AppPaths,
    pub locator: &'a dyn RcloneLocator,
    pub network: &'a dyn NetworkCheck,
    pub metered: &'a dyn MeteredCheck,
}

/// Why nothing was attempted. None of these is an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotRunReason {
    Disabled,
    Paused,
    Offline,
    /// `skip_on_metered` is set and the connection is billed by volume.
    Metered,
}

#[derive(Debug)]
pub enum RunResult {
    /// Another run of this job is in progress: we leave quietly.
    AlreadyRunning,
    NotRun(NotRunReason),
    /// Stopped before or while starting rclone (safety check, rclone missing...).
    Failed(ErrorInfo),
    /// rclone ran to its end.
    Finished {
        outcome: Outcome,
        summary: Box<RunSummary>,
    },
}

impl RunResult {
    /// Exit code of `cloudsave-cli`: non-zero only when something needs attention
    /// at the systemd level (failed run). Warnings and "offline" are not failures.
    pub fn exit_code(&self) -> i32 {
        match self {
            RunResult::Failed(_) => 1,
            RunResult::Finished { outcome, .. } => match outcome.state {
                RunState::Error | RunState::Interrupted => 1,
                _ => 0,
            },
            RunResult::AlreadyRunning | RunResult::NotRun(_) => 0,
        }
    }
}

/// Run a job (for real, or as a preview with [`RunKind::DryRun`]).
///
/// A dry run ignores `enabled`/`paused` (a job is previewed before it is
/// activated) and never touches `status.json`.
pub fn run_job(ctx: &RunContext, job: &Job, kind: RunKind) -> Result<RunResult> {
    job.validate()?;
    let real = kind == RunKind::Real;
    let store = StatusStore::new(ctx.paths);

    // 1. Lock: a second run of the same job leaves without an error.
    let Some(lock) = JobLock::try_acquire(ctx.paths, &job.id)? else {
        return Ok(RunResult::AlreadyRunning);
    };

    // 2. enabled / paused.
    if real {
        if !job.enabled {
            return Ok(RunResult::NotRun(NotRunReason::Disabled));
        }
        if job.paused {
            store.update(&job.id, |s| s.state = RunState::Paused)?;
            return Ok(RunResult::NotRun(NotRunReason::Paused));
        }
    }

    // 3. Safety checks, all *before* rclone is started.
    let fail = |kind: ErrorKind, message: String| -> Result<RunResult> {
        let info = ErrorInfo { kind, message };
        if real {
            record_failure(&store, &job.id, &info)?;
        }
        Ok(RunResult::Failed(info))
    };
    if let Err(message) = check_source(&job.source) {
        return fail(ErrorKind::SourceUnavailable, message);
    }
    let rclone = match Rclone::detect(ctx.locator) {
        Ok(rclone) => rclone,
        Err(e) => return fail(ErrorKind::RcloneUnavailable, e.to_string()),
    };
    // A `local` remote (used by the tests) needs no network. When the type is
    // unknown we check anyway: that is the safe side.
    let remote_type = rclone.remote_type(&ctx.paths.rclone_conf(), &job.remote);
    let needs_network = remote_type.as_deref() != Some("local");
    if needs_network && !ctx.network.is_online() {
        if real {
            store.update(&job.id, |s| {
                s.state = RunState::Offline;
                s.finished_at = Some(now_rfc3339());
                s.progress = None;
            })?;
        }
        return Ok(RunResult::NotRun(NotRunReason::Offline));
    }

    // The person asked not to back up on a metered connection. Only scheduled
    // runs obey: a preview is a manual action. Nothing is recorded, the next
    // timer tick tries again.
    if real && job.schedule.skip_on_metered && ctx.metered.is_metered() {
        return Ok(RunResult::NotRun(NotRunReason::Metered));
    }

    // 4. Regenerate the filter file from the configuration.
    let filter_path = ctx.paths.filter_file(&job.id);
    let filter_text = build_filter_file(&job.exclude);
    if let Err(e) = write_atomic(&filter_path, filter_text.as_bytes(), 0o600) {
        return fail(ErrorKind::Internal, e.to_string());
    }

    // 5. Mark the job as running.
    if real {
        store.update(&job.id, |s| {
            s.state = RunState::Running;
            s.started_at = Some(now_rfc3339());
            s.finished_at = None;
            s.progress = None;
            s.last_error = None;
        })?;
    }

    // 6-7. Run rclone and translate the result.
    match execute(ctx, job, kind, &rclone, &store, &lock) {
        Ok((outcome, summary)) => {
            if real {
                record_outcome(&store, &job.id, &outcome)?;
            }
            Ok(RunResult::Finished {
                outcome,
                summary: Box::new(summary),
            })
        }
        Err(e) => {
            // Never leave "running" behind because of an internal failure.
            let info = ErrorInfo {
                kind: ErrorKind::Internal,
                message: e.to_string(),
            };
            if real {
                record_failure(&store, &job.id, &info)?;
            }
            Ok(RunResult::Failed(info))
        }
    }
}

/// The source must exist, be a readable folder, and contain something.
///
/// An empty folder is the typical sign of a disk that is not mounted. Backing
/// it up is useless and, with `sync`, would wipe the destination
/// (docs/spikes.md §3.3). rclone does not protect against that, so we do.
fn check_source(source: &Path) -> std::result::Result<(), String> {
    let shown = source.display();
    let metadata = fs::metadata(source)
        .map_err(|e| format!("source folder {shown} is not accessible: {e}"))?;
    if !metadata.is_dir() {
        return Err(format!("source {shown} is not a folder"));
    }
    let mut entries =
        fs::read_dir(source).map_err(|e| format!("source folder {shown} cannot be read: {e}"))?;
    if entries.next().is_none() {
        return Err(format!(
            "source folder {shown} is empty (is the disk mounted?)"
        ));
    }
    Ok(())
}

/// Start rclone, follow its log until it ends, and classify the result.
fn execute(
    ctx: &RunContext,
    job: &Job,
    kind: RunKind,
    rclone: &Rclone,
    store: &StatusStore,
    lock: &JobLock,
) -> Result<(Outcome, RunSummary)> {
    let real = kind == RunKind::Real;
    let today = chrono::Local::now().date_naive();
    rotate(ctx.paths, &job.id, today);
    let mut log = RunLog::open(ctx.paths, &job.id, today);

    // The arguments go straight to the program: no shell is involved.
    let args = build_args(job, ctx.paths, kind);
    log.line(&format!(
        "# {} {} job '{}' with rclone {}",
        now_rfc3339(),
        if real { "run" } else { "dry-run" },
        job.id,
        rclone.version
    ));
    log.line(&format!(
        "# command: {} {}",
        rclone.binary.display(),
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    ));

    let mut child = Command::new(&rclone.binary)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Io {
            action: "cannot start",
            path: rclone.binary.clone(),
            source,
        })?;

    // Lets "Stop" find the process (stop.rs).
    lock.record_pid(child.id());

    let mut summary = RunSummary::default();
    if let Some(stderr) = child.stderr.take() {
        let mut reader = BufReader::new(stderr);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) => break, // rclone closed its output: it is finishing
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("cannot read rclone output: {e}");
                    break;
                }
            }
            // Lossy: a file name that is not valid UTF-8 must not stop the run.
            let text = String::from_utf8_lossy(&buffer);
            let line = text.trim_end_matches(['\n', '\r']);
            log.line(line);

            let event = parse_line(line);
            if let (true, LogEvent::Stats(stats)) = (real, &event) {
                let progress = Progress::from(stats);
                // A failed status write must never interrupt the backup.
                if let Err(e) = store.update(&job.id, |s| s.progress = Some(progress)) {
                    tracing::warn!("cannot update progress: {e}");
                }
            }
            summary.record(event);
        }
    }

    let exit = child.wait().map_err(|source| Error::Io {
        action: "cannot wait for",
        path: rclone.binary.clone(),
        source,
    })?;
    lock.clear_pid();
    let outcome = classify(exit.code(), &summary);
    log.line(&format!(
        "# finished: state={}, exit code={:?}",
        outcome.state.as_str(),
        exit.code()
    ));
    Ok((outcome, summary))
}

/// Write the final state of a run that went through rclone.
fn record_outcome(store: &StatusStore, job_id: &str, outcome: &Outcome) -> Result<()> {
    let finished_at = now_rfc3339();
    store.update(job_id, |s| {
        s.state = outcome.state;
        s.finished_at = Some(finished_at.clone());
        s.progress = None;
        s.last_error = outcome.error.clone();
        s.last_result = Some(LastResult {
            state: outcome.state,
            finished_at,
            transferred_files: outcome.transferred_files,
            errors: outcome.errors,
        });
    })
}

/// Write the final state of a run that failed before or around rclone.
fn record_failure(store: &StatusStore, job_id: &str, info: &ErrorInfo) -> Result<()> {
    let finished_at = now_rfc3339();
    store.update(job_id, |s| {
        s.state = RunState::Error;
        s.finished_at = Some(finished_at.clone());
        s.progress = None;
        s.last_error = Some(info.clone());
        s.last_result = Some(LastResult {
            state: RunState::Error,
            finished_at,
            transferred_files: 0,
            errors: 0,
        });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_checks() {
        let dir = tempfile::tempdir().unwrap();
        // Absent.
        assert!(check_source(&dir.path().join("missing")).is_err());
        // Empty folder: the "disk not mounted" case.
        let empty = dir.path().join("empty");
        fs::create_dir(&empty).unwrap();
        let message = check_source(&empty).unwrap_err();
        assert!(message.contains("empty"), "{message}");
        // A file is not a folder.
        let file = dir.path().join("file");
        fs::write(&file, "x").unwrap();
        assert!(check_source(&file).is_err());
        // A folder with only a hidden file counts as non-empty.
        let hidden = dir.path().join("hidden");
        fs::create_dir(&hidden).unwrap();
        fs::write(hidden.join(".config"), "x").unwrap();
        assert!(check_source(&hidden).is_ok());
    }
}
