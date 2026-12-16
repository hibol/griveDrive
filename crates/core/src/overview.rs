//! What the desktop app shows: the state of every configured job, plus one
//! summary used for the tray icon (SPEC.md §5.1).
//!
//! This is pure data: no file is read here. The caller passes the config and
//! the (effective) status, which keeps the rules easy to test.

use serde::Serialize;

use crate::config::Config;
use crate::status::{ErrorInfo, JobStatus, LastResult, Progress, RunState, StatusFile};

/// Which tray icon to show. Serialized in `snake_case` for the frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IconKind {
    /// Everything is saved (or nothing ran yet).
    Ok,
    /// At least one backup is running.
    Running,
    /// Needs a look, but nothing is broken (some files skipped, daily quota...).
    Warning,
    /// At least one job failed.
    Error,
    /// Every job is paused or disabled.
    Paused,
}

/// One job as the interface needs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobOverview {
    pub id: String,
    pub name: String,
    /// State to display. A paused or disabled job is shown as `paused`
    /// whatever `status.json` last said: the configuration wins.
    pub state: RunState,
    pub enabled: bool,
    pub paused: bool,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub next_run: Option<String>,
    pub progress: Option<Progress>,
    pub last_result: Option<LastResult>,
    pub last_error: Option<ErrorInfo>,
}

/// The whole picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Overview {
    pub icon: IconKind,
    pub jobs: Vec<JobOverview>,
    pub running: usize,
    pub errors: usize,
    pub warnings: usize,
}

impl Overview {
    /// Combine the configuration (which jobs exist, which are paused) with the
    /// status (what happened). Jobs only present in the status are ignored:
    /// they were deleted from the configuration.
    pub fn build(config: &Config, status: &StatusFile) -> Self {
        let jobs: Vec<JobOverview> = config
            .jobs
            .iter()
            .map(|job| {
                let known = status.jobs.get(&job.id).cloned().unwrap_or_default();
                job_overview(&job.id, &job.name, job.enabled, job.paused, known)
            })
            .collect();

        let count = |wanted: fn(RunState) -> bool| jobs.iter().filter(|j| wanted(j.state)).count();
        let running = count(|s| s == RunState::Running);
        let errors = count(|s| s == RunState::Error);
        let warnings = count(|s| {
            matches!(
                s,
                RunState::Warning | RunState::QuotaDeferred | RunState::Interrupted
            )
        });
        let all_paused = !jobs.is_empty() && jobs.iter().all(|j| j.state == RunState::Paused);

        // Priority: a running backup is what the user most wants to see move;
        // then what needs attention, from the worst to the mildest.
        let icon = if running > 0 {
            IconKind::Running
        } else if errors > 0 {
            IconKind::Error
        } else if warnings > 0 {
            IconKind::Warning
        } else if all_paused {
            IconKind::Paused
        } else {
            IconKind::Ok
        };

        Overview {
            icon,
            jobs,
            running,
            errors,
            warnings,
        }
    }
}

fn job_overview(
    id: &str,
    name: &str,
    enabled: bool,
    paused: bool,
    status: JobStatus,
) -> JobOverview {
    // A run in progress is always shown, even if the user paused the job
    // meanwhile: pausing does not stop a running backup.
    let state = if (paused || !enabled) && status.state != RunState::Running {
        RunState::Paused
    } else {
        status.state
    };
    JobOverview {
        id: id.to_string(),
        name: name.to_string(),
        state,
        enabled,
        paused,
        started_at: status.started_at,
        finished_at: status.finished_at,
        next_run: status.next_run,
        progress: status.progress,
        last_result: status.last_result,
        last_error: status.last_error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::Job;

    fn job(id: &str, enabled: bool, paused: bool) -> Job {
        // Built through TOML so the test does not depend on every field.
        let text = format!(
            r#"
            id = "{id}"
            name = "Job {id}"
            source = "/data"
            remote = "gdrive"
            destination = "Backup"
            enabled = {enabled}
            paused = {paused}
            "#
        );
        toml::from_str(&text).unwrap()
    }

    fn config(jobs: Vec<Job>) -> Config {
        Config {
            jobs,
            ..Config::default()
        }
    }

    fn status(entries: &[(&str, RunState)]) -> StatusFile {
        let mut file = StatusFile::default();
        for (id, state) in entries {
            file.jobs.insert(
                id.to_string(),
                JobStatus {
                    state: *state,
                    ..JobStatus::default()
                },
            );
        }
        file
    }

    #[test]
    fn no_jobs_is_ok() {
        let overview = Overview::build(&Config::default(), &StatusFile::default());
        assert_eq!(overview.icon, IconKind::Ok);
        assert!(overview.jobs.is_empty());
    }

    #[test]
    fn a_job_without_status_is_idle() {
        let overview =
            Overview::build(&config(vec![job("a", true, false)]), &StatusFile::default());
        assert_eq!(overview.jobs[0].state, RunState::Idle);
        assert_eq!(overview.icon, IconKind::Ok);
    }

    #[test]
    fn running_beats_error_and_error_beats_warning() {
        let cfg = config(vec![
            job("a", true, false),
            job("b", true, false),
            job("c", true, false),
        ]);
        let all = status(&[
            ("a", RunState::Running),
            ("b", RunState::Error),
            ("c", RunState::Warning),
        ]);
        assert_eq!(Overview::build(&cfg, &all).icon, IconKind::Running);

        let no_run = status(&[
            ("a", RunState::Ok),
            ("b", RunState::Error),
            ("c", RunState::Warning),
        ]);
        let overview = Overview::build(&cfg, &no_run);
        assert_eq!(overview.icon, IconKind::Error);
        assert_eq!((overview.errors, overview.warnings), (1, 1));

        let mild = status(&[
            ("a", RunState::Ok),
            ("b", RunState::Ok),
            ("c", RunState::QuotaDeferred),
        ]);
        assert_eq!(Overview::build(&cfg, &mild).icon, IconKind::Warning);
    }

    #[test]
    fn interrupted_is_a_warning_and_offline_is_not() {
        let cfg = config(vec![job("a", true, false)]);
        let interrupted = status(&[("a", RunState::Interrupted)]);
        assert_eq!(Overview::build(&cfg, &interrupted).icon, IconKind::Warning);
        let offline = status(&[("a", RunState::Offline)]);
        assert_eq!(Overview::build(&cfg, &offline).icon, IconKind::Ok);
    }

    #[test]
    fn configuration_wins_over_a_stale_status() {
        let cfg = config(vec![job("a", true, true), job("b", false, false)]);
        let stale = status(&[("a", RunState::Error), ("b", RunState::Error)]);
        let overview = Overview::build(&cfg, &stale);
        assert!(overview.jobs.iter().all(|j| j.state == RunState::Paused));
        assert_eq!(overview.icon, IconKind::Paused);
        assert_eq!(overview.errors, 0);
    }

    #[test]
    fn one_active_job_prevents_the_paused_icon() {
        let cfg = config(vec![job("a", true, true), job("b", true, false)]);
        let overview = Overview::build(&cfg, &status(&[("b", RunState::Ok)]));
        assert_eq!(overview.icon, IconKind::Ok);
    }

    #[test]
    fn a_running_backup_stays_visible_when_paused_meanwhile() {
        let cfg = config(vec![job("a", true, true)]);
        let overview = Overview::build(&cfg, &status(&[("a", RunState::Running)]));
        assert_eq!(overview.jobs[0].state, RunState::Running);
        assert_eq!(overview.icon, IconKind::Running);
    }

    #[test]
    fn jobs_deleted_from_the_config_are_ignored() {
        let overview = Overview::build(&Config::default(), &status(&[("ghost", RunState::Error)]));
        assert_eq!(overview.icon, IconKind::Ok);
        assert!(overview.jobs.is_empty());
    }
}
