//! Creating, changing and deleting jobs (what the desktop app's forms do).
//!
//! Every change goes to `config.toml` first, then to the scheduler, so that the
//! timers always match the configuration. Deleting a job removes its timer and
//! its entry; it never touches the files already on the remote (CLAUDE.md,
//! principle 3).

use crate::config::Config;
use crate::error::{Error, Result};
use crate::jobs::{validate_id, Job};
use crate::paths::AppPaths;
use crate::scheduler::Scheduler;

/// Build a job id from a display name: lowercase letters, digits and `-`,
/// made unique among `taken` (`my-photos`, `my-photos-2`...).
pub fn make_job_id(name: &str, taken: &[String]) -> String {
    let mut slug = String::new();
    let mut last_was_dash = true; // avoids a leading dash
    for c in name.chars() {
        let lower = c.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            slug.push(lower);
            last_was_dash = false;
        } else if !last_was_dash {
            slug.push('-');
            last_was_dash = true;
        }
    }
    let mut slug = slug.trim_end_matches('-').to_string();
    if slug.is_empty() {
        slug = "backup".to_string();
    }
    slug.truncate(30); // leaves room for a "-N" suffix inside the 40 limit
    let slug = slug.trim_end_matches('-').to_string();

    let mut candidate = slug.clone();
    let mut n = 2;
    while taken.contains(&candidate) {
        candidate = format!("{slug}-{n}");
        n += 1;
    }
    candidate
}

/// What [`save_job`] did.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SavedJob {
    pub job: Job,
    /// The configuration is saved, but the timer could not be installed
    /// (systemd missing, no user session...). The text is for the person.
    pub schedule_error: Option<String>,
}

/// The job as `save_job` would store it, for things done before saving (the
/// preview, the command shown in "Advanced"): a new job gets the id that its
/// name will give it. A job that already has an id is returned unchanged.
pub fn with_provisional_id(paths: &AppPaths, job: &Job) -> Job {
    let mut job = job.clone();
    if job.id.is_empty() {
        let taken: Vec<String> = Config::load_or_default(paths)
            .map(|config| config.jobs.iter().map(|j| j.id.clone()).collect())
            .unwrap_or_default();
        job.id = make_job_id(&job.name, &taken);
    }
    job
}

/// Add a job, or replace the one with the same id. A job with an empty id is
/// new: its id is made from its name.
///
/// The configuration is what the person asked for, so it is saved first. If
/// the timer then cannot be installed, that is reported in `schedule_error`
/// rather than as a failure: nothing the person typed is lost.
pub fn save_job(paths: &AppPaths, scheduler: &dyn Scheduler, mut job: Job) -> Result<SavedJob> {
    let mut config = Config::load_or_default(paths)?;
    if job.id.is_empty() {
        let taken: Vec<String> = config.jobs.iter().map(|j| j.id.clone()).collect();
        job.id = make_job_id(&job.name, &taken);
    }
    validate_id(&job.id)?;
    match config.jobs.iter_mut().find(|j| j.id == job.id) {
        Some(existing) => *existing = job.clone(),
        None => config.jobs.push(job.clone()),
    }
    config.save(paths)?; // validates the whole file first
    let schedule_error = scheduler.apply(&job).err().map(|e| e.to_string());
    if let Some(message) = &schedule_error {
        tracing::warn!("job '{}' saved but not scheduled: {message}", job.id);
    }
    Ok(SavedJob {
        job,
        schedule_error,
    })
}

/// Remove a job from the configuration and remove its timer.
pub fn delete_job(paths: &AppPaths, scheduler: &dyn Scheduler, job_id: &str) -> Result<()> {
    let mut config = Config::load_or_default(paths)?;
    let before = config.jobs.len();
    config.jobs.retain(|j| j.id != job_id);
    if config.jobs.len() == before {
        return Err(Error::UnknownJob(job_id.to_string()));
    }
    config.save(paths)?;
    scheduler.remove(job_id)
}

/// Pause or resume one job. The timer stays: a paused run exits at once and
/// shows "paused" (SPEC.md §4.5 step 2).
pub fn set_paused(paths: &AppPaths, job_id: &str, paused: bool) -> Result<()> {
    let mut config = Config::load_or_default(paths)?;
    let job = config
        .jobs
        .iter_mut()
        .find(|j| j.id == job_id)
        .ok_or_else(|| Error::UnknownJob(job_id.to_string()))?;
    job.paused = paused;
    config.save(paths)
}

/// Pause every job, or resume every job (the tray menu's "Pause" entry).
pub fn set_all_paused(paths: &AppPaths, paused: bool) -> Result<()> {
    let mut config = Config::load_or_default(paths)?;
    for job in config.jobs.iter_mut() {
        job.paused = paused;
    }
    config.save(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler::TimerInfo;
    use std::cell::RefCell;
    use std::path::Path;

    /// Remembers what it was asked, like the fake `systemctl` of the scheduler tests.
    #[derive(Default)]
    struct RecordingScheduler {
        applied: RefCell<Vec<String>>,
        removed: RefCell<Vec<String>>,
        fail_apply: bool,
    }

    impl Scheduler for RecordingScheduler {
        fn apply(&self, job: &Job) -> Result<()> {
            if self.fail_apply {
                return Err(Error::Systemd("boom".into()));
            }
            self.applied.borrow_mut().push(job.id.clone());
            Ok(())
        }
        fn remove(&self, job_id: &str) -> Result<()> {
            self.removed.borrow_mut().push(job_id.to_string());
            Ok(())
        }
        fn timer_info(&self, _: &str) -> Result<TimerInfo> {
            Ok(TimerInfo::default())
        }
        fn installed_job_ids(&self) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
    }

    fn paths(dir: &Path) -> AppPaths {
        AppPaths::with_roots(&dir.join("config"), &dir.join("state"))
    }

    fn job(id: &str, name: &str) -> Job {
        toml::from_str(&format!(
            "id = \"{id}\"\nname = \"{name}\"\nsource = \"/data\"\nremote = \"gdrive\"\ndestination = \"B\"\n"
        ))
        .unwrap()
    }

    #[test]
    fn ids_come_from_names_and_stay_unique() {
        let none: Vec<String> = vec![];
        assert_eq!(make_job_id("My Photos", &none), "my-photos");
        assert_eq!(make_job_id("  Données été!! ", &none), "donn-es-t");
        assert_eq!(make_job_id("???", &none), "backup");
        let taken = vec!["my-photos".to_string(), "my-photos-2".to_string()];
        assert_eq!(make_job_id("My Photos", &taken), "my-photos-3");
        let long = make_job_id(&"a".repeat(100), &none);
        assert!(validate_id(&long).is_ok());
        assert!(validate_id(&make_job_id(&"a".repeat(100), &[long])).is_ok());
    }

    #[test]
    fn an_unsaved_job_gets_the_id_that_saving_will_give_it() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let before = with_provisional_id(&paths, &job("", "Work files"));
        assert_eq!(before.id, "work-files");
        let scheduler = RecordingScheduler::default();
        let saved = save_job(&paths, &scheduler, job("", "Work files")).unwrap();
        assert_eq!(saved.job.id, before.id);
        // A job that already has an id keeps it.
        assert_eq!(with_provisional_id(&paths, &job("mine", "Work")).id, "mine");
        // The same name again: the next free id, as `save_job` will pick.
        assert_eq!(
            with_provisional_id(&paths, &job("", "Work files")).id,
            "work-files-2"
        );
    }

    #[test]
    fn a_new_job_gets_an_id_is_saved_and_scheduled() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let scheduler = RecordingScheduler::default();
        let saved = save_job(&paths, &scheduler, job("", "Work files")).unwrap();
        assert_eq!(saved.job.id, "work-files");
        assert!(saved.schedule_error.is_none());
        assert_eq!(Config::load(&paths).unwrap().jobs.len(), 1);
        assert_eq!(*scheduler.applied.borrow(), ["work-files"]);
    }

    #[test]
    fn saving_an_existing_id_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let scheduler = RecordingScheduler::default();
        save_job(&paths, &scheduler, job("a", "First")).unwrap();
        save_job(&paths, &scheduler, job("a", "Renamed")).unwrap();
        let config = Config::load(&paths).unwrap();
        assert_eq!(config.jobs.len(), 1);
        assert_eq!(config.jobs[0].name, "Renamed");
    }

    #[test]
    fn an_invalid_job_is_not_saved_nor_scheduled() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let scheduler = RecordingScheduler::default();
        let mut bad = job("a", "A");
        bad.source = "relative/path".into();
        assert!(save_job(&paths, &scheduler, bad).is_err());
        assert!(Config::load_or_default(&paths).unwrap().jobs.is_empty());
        assert!(scheduler.applied.borrow().is_empty());
    }

    #[test]
    fn a_scheduler_failure_is_reported_but_the_job_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let scheduler = RecordingScheduler {
            fail_apply: true,
            ..RecordingScheduler::default()
        };
        let saved = save_job(&paths, &scheduler, job("a", "A")).unwrap();
        assert!(saved.schedule_error.unwrap().contains("boom"));
        // The user's input is not lost: the timer can be installed later.
        assert_eq!(Config::load(&paths).unwrap().jobs.len(), 1);
    }

    #[test]
    fn delete_removes_the_entry_and_the_timer() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let scheduler = RecordingScheduler::default();
        save_job(&paths, &scheduler, job("a", "A")).unwrap();
        save_job(&paths, &scheduler, job("b", "B")).unwrap();
        delete_job(&paths, &scheduler, "a").unwrap();
        let ids: Vec<String> = Config::load(&paths)
            .unwrap()
            .jobs
            .into_iter()
            .map(|j| j.id)
            .collect();
        assert_eq!(ids, ["b"]);
        assert_eq!(*scheduler.removed.borrow(), ["a"]);
        assert!(matches!(
            delete_job(&paths, &scheduler, "zzz"),
            Err(Error::UnknownJob(_))
        ));
    }

    #[test]
    fn pause_and_resume() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        let scheduler = RecordingScheduler::default();
        save_job(&paths, &scheduler, job("a", "A")).unwrap();
        save_job(&paths, &scheduler, job("b", "B")).unwrap();
        set_paused(&paths, "a", true).unwrap();
        let paused = |p: &AppPaths| -> Vec<bool> {
            Config::load(p)
                .unwrap()
                .jobs
                .iter()
                .map(|j| j.paused)
                .collect()
        };
        assert_eq!(paused(&paths), [true, false]);
        set_all_paused(&paths, true).unwrap();
        assert_eq!(paused(&paths), [true, true]);
        set_all_paused(&paths, false).unwrap();
        assert_eq!(paused(&paths), [false, false]);
        assert!(set_paused(&paths, "zzz", true).is_err());
    }
}
