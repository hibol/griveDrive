//! The log file of a run, and its rotation (SPEC.md §4.3 and §7).
//!
//! One file per job and per day: `logs/<job-id>-<YYYY-MM-DD>.log`. Everything
//! rclone prints is copied there (after secrets are stripped). These are our
//! own files, not user data, so deleting old ones is allowed.

use std::fs::{self, File, OpenOptions};
use std::io::Write;

use chrono::NaiveDate;

use crate::paths::AppPaths;
use crate::rclone::redact_secrets;

/// Logs older than this are removed.
pub const MAX_AGE_DAYS: i64 = 30;
/// Per job: when the logs exceed this size, the oldest are removed.
pub const MAX_TOTAL_BYTES: u64 = 20 * 1024 * 1024;

/// Appends lines to today's log of a job. Failing to log never stops a backup:
/// on error we warn once and carry on without a file.
pub struct RunLog {
    file: Option<File>,
}

impl RunLog {
    pub fn open(paths: &AppPaths, job_id: &str, today: NaiveDate) -> RunLog {
        let path = paths.log_file(job_id, &today.format("%Y-%m-%d").to_string());
        let opened = fs::create_dir_all(paths.log_dir())
            .and_then(|()| OpenOptions::new().create(true).append(true).open(&path));
        match opened {
            Ok(file) => RunLog { file: Some(file) },
            Err(e) => {
                tracing::warn!("cannot open log file {}: {e}", path.display());
                RunLog { file: None }
            }
        }
    }

    /// A log that goes nowhere (used by tests).
    pub fn disabled() -> RunLog {
        RunLog { file: None }
    }

    /// Write one line. Secrets are removed first.
    pub fn line(&mut self, text: &str) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        let result = writeln!(file, "{}", redact_secrets(text));
        if let Err(e) = result {
            tracing::warn!("cannot write to the log file: {e}");
            self.file = None; // stop trying
        }
    }
}

/// Remove the logs of one job that are too old or too big.
pub fn rotate(paths: &AppPaths, job_id: &str, today: NaiveDate) {
    let prefix = format!("{job_id}-");
    let Ok(entries) = fs::read_dir(paths.log_dir()) else {
        return; // no log folder yet
    };

    // (date, path, size) of this job's log files.
    let mut logs = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        let Some(date_text) = rest.strip_suffix(".log") else {
            continue;
        };
        // Strict parsing: "data-2-2026-12-16.log" belongs to another job and
        // does not parse as a bare date here, so it is left alone.
        let Ok(date) = NaiveDate::parse_from_str(date_text, "%Y-%m-%d") else {
            continue;
        };
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        logs.push((date, entry.path(), size));
    }

    // Newest first, so the budget is spent on recent logs.
    logs.sort_by_key(|(date, _, _)| std::cmp::Reverse(*date));
    let mut total = 0;
    for (date, path, size) in logs {
        total += size;
        let too_old = (today - date).num_days() > MAX_AGE_DAYS;
        let too_big = total > MAX_TOTAL_BYTES;
        if too_old || too_big {
            if let Err(e) = fs::remove_file(&path) {
                tracing::warn!("cannot remove old log {}: {e}", path.display());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn test_paths(dir: &Path) -> AppPaths {
        AppPaths::with_roots(&dir.join("config"), &dir.join("state"))
    }

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn touch_log(paths: &AppPaths, name: &str, bytes: usize) {
        fs::create_dir_all(paths.log_dir()).unwrap();
        fs::write(paths.log_dir().join(name), vec![b'x'; bytes]).unwrap();
    }

    fn names(paths: &AppPaths) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(paths.log_dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn lines_are_appended_and_secrets_removed() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let mut log = RunLog::open(&paths, "data", day("2026-12-16"));
        log.line("first");
        log.line("token refresh_token=SECRET123 done");
        drop(log);
        let mut again = RunLog::open(&paths, "data", day("2026-12-16"));
        again.line("second run, same day");
        drop(again);
        let text = fs::read_to_string(paths.log_file("data", "2026-12-16")).unwrap();
        assert_eq!(text.lines().count(), 3);
        assert!(!text.contains("SECRET123"));
    }

    #[test]
    fn old_logs_are_removed_recent_ones_kept() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        touch_log(&paths, "data-2026-10-01.log", 10);
        touch_log(&paths, "data-2026-11-20.log", 10);
        touch_log(&paths, "data-2026-12-16.log", 10);
        rotate(&paths, "data", day("2026-12-16"));
        assert_eq!(
            names(&paths),
            ["data-2026-11-20.log", "data-2026-12-16.log"]
        );
    }

    #[test]
    fn rotation_never_touches_another_job_or_foreign_files() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        touch_log(&paths, "data-2-2020-01-01.log", 10); // job "data-2", very old
        touch_log(&paths, "other-2020-01-01.log", 10);
        touch_log(&paths, "data-notes.log", 10);
        touch_log(&paths, "data-2020-01-01.txt", 10);
        rotate(&paths, "data", day("2026-12-16"));
        assert_eq!(names(&paths).len(), 4);
    }

    #[test]
    fn the_size_budget_removes_the_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        // Two files fit in the budget, a third does not.
        let big = (MAX_TOTAL_BYTES as usize / 2) - 1;
        touch_log(&paths, "data-2026-12-14.log", big);
        touch_log(&paths, "data-2026-12-15.log", big);
        touch_log(&paths, "data-2026-12-16.log", big);
        rotate(&paths, "data", day("2026-12-16"));
        assert_eq!(
            names(&paths),
            ["data-2026-12-15.log", "data-2026-12-16.log"]
        );
    }

    #[test]
    fn rotation_without_a_log_folder_is_harmless() {
        let dir = tempfile::tempdir().unwrap();
        rotate(&test_paths(dir.path()), "data", day("2026-12-16"));
    }
}
