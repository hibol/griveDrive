//! The job model: what to back up, where, how and when (SPEC.md §4.4).
//!
//! A job knows nothing about Google Drive: `remote` is the name of any rclone
//! remote, and `destination` a path on it.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// `copy` never deletes anything on the remote; `sync` mirrors the source and
/// can delete (CLAUDE.md, principle 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Copy,
    Sync,
}

/// Transfer speed profile. The values written in `config.toml` are French words
/// chosen by the SPEC, hence the explicit `rename`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Profile {
    #[serde(rename = "prudent")]
    Cautious,
    #[default]
    #[serde(rename = "normal")]
    Normal,
    #[serde(rename = "rapide")]
    Fast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Frequency {
    #[default]
    Daily,
    Weekly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl Weekday {
    /// The three-letter name systemd calendar expressions use.
    pub fn systemd_name(&self) -> &'static str {
        match self {
            Weekday::Mon => "Mon",
            Weekday::Tue => "Tue",
            Weekday::Wed => "Wed",
            Weekday::Thu => "Thu",
            Weekday::Fri => "Fri",
            Weekday::Sat => "Sat",
            Weekday::Sun => "Sun",
        }
    }
}

/// When the job runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    #[serde(default)]
    pub frequency: Frequency,
    /// Local time, `HH:MM`.
    #[serde(default = "default_time")]
    pub time: String,
    /// Required when `frequency` is weekly.
    #[serde(default)]
    pub weekday: Option<Weekday>,
    #[serde(default = "default_true")]
    pub ac_power_only: bool,
    #[serde(default)]
    pub skip_on_metered: bool,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            frequency: Frequency::Daily,
            time: default_time(),
            weekday: None,
            ac_power_only: true,
            skip_on_metered: false,
        }
    }
}

/// What is left out. We only ever exclude: a new folder is saved by default
/// (CLAUDE.md, principle 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exclude {
    /// Folders to skip, relative to the source (`/Videos/raw`). Taken literally.
    #[serde(default)]
    pub paths: Vec<String>,
    /// rclone glob patterns applied at any depth (`node_modules`, `*.tmp`).
    #[serde(default = "default_global_patterns")]
    pub global_patterns: Vec<String>,
    /// A folder containing a file with this name is skipped. Empty = disabled.
    #[serde(default = "default_marker_file")]
    pub marker_file: String,
    /// Skip folders containing a `CACHEDIR.TAG` file.
    #[serde(default = "default_true")]
    pub exclude_caches: bool,
}

impl Default for Exclude {
    fn default() -> Self {
        Self {
            paths: Vec::new(),
            global_patterns: default_global_patterns(),
            marker_file: default_marker_file(),
            exclude_caches: true,
        }
    }
}

/// One backup job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// Stable identifier, also used in file names and systemd unit names.
    pub id: String,
    pub name: String,
    /// Absolute path of the local folder to back up.
    pub source: PathBuf,
    /// Name of the rclone remote (a section of `rclone.conf`).
    pub remote: String,
    /// Path on the remote. Never empty: a `sync` to the root would be dangerous.
    pub destination: String,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub profile: Profile,
    /// `sync` only: rclone stops after this many deletions (`--max-delete`).
    #[serde(default = "default_max_delete")]
    pub max_delete: u32,
    #[serde(default)]
    pub schedule: Schedule,
    #[serde(default)]
    pub exclude: Exclude,
}

impl Job {
    /// A blank job with the safe defaults, for the "new backup" form. `id` and
    /// `name` are empty (the id is made from the name when saving) and the
    /// source is not chosen yet, so it does not pass [`validate`](Self::validate).
    pub fn template(remote: &str) -> Job {
        Job {
            id: String::new(),
            name: String::new(),
            source: PathBuf::new(),
            remote: remote.to_string(),
            destination: String::new(),
            mode: Mode::Copy,
            enabled: true,
            paused: false,
            profile: Profile::Normal,
            max_delete: default_max_delete(),
            schedule: Schedule::default(),
            exclude: Exclude::default(),
        }
    }

    /// Check every value. Called when loading and before saving, so the rest of
    /// the code can trust a `Job` it receives.
    pub fn validate(&self) -> Result<()> {
        validate_id(&self.id)?;
        let id = &self.id;
        let invalid = |what: &str| Error::ConfigInvalid(format!("job '{id}': {what}"));

        if self.name.trim().is_empty() {
            return Err(invalid("name is empty"));
        }
        if !self.source.is_absolute() {
            return Err(invalid("source must be an absolute path"));
        }
        if has_control_chars(&self.source.to_string_lossy()) {
            return Err(invalid("source contains a control character"));
        }
        validate_remote_name(&self.remote).map_err(|why| invalid(&why))?;
        if self.destination.trim().is_empty() {
            return Err(invalid("destination is empty"));
        }
        if has_control_chars(&self.destination) {
            return Err(invalid("destination contains a control character"));
        }
        if self.max_delete == 0 {
            return Err(invalid("max_delete must be at least 1"));
        }
        validate_time(&self.schedule.time).map_err(|why| invalid(&why))?;
        if self.schedule.frequency == Frequency::Weekly && self.schedule.weekday.is_none() {
            return Err(invalid("a weekly schedule needs a weekday"));
        }
        for pattern in &self.exclude.global_patterns {
            if pattern.trim().is_empty() || has_control_chars(pattern) {
                return Err(invalid(
                    "a global pattern is empty or has a control character",
                ));
            }
        }
        for path in &self.exclude.paths {
            crate::filters::split_exclude_path(path).map_err(|why| invalid(&why))?;
        }
        let marker = &self.exclude.marker_file;
        if marker.contains('/') || has_control_chars(marker) {
            return Err(invalid("marker_file must be a plain file name"));
        }
        Ok(())
    }
}

/// Ids end up in file names and unit names: keep them boring.
pub fn validate_id(id: &str) -> Result<()> {
    let ok_chars = id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if id.is_empty() || id.len() > 40 || !ok_chars || id.starts_with('-') {
        return Err(Error::ConfigInvalid(format!(
            "job id '{id}' must be 1-40 characters of a-z, 0-9 and '-', not starting with '-'"
        )));
    }
    Ok(())
}

/// A remote name is glued to the destination as `name:path`. It must not
/// contain `:` and must not start with `-` (rclone would read it as a flag).
pub fn validate_remote_name(name: &str) -> std::result::Result<(), String> {
    let ok_chars = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '@' | '-'));
    if name.is_empty() || !ok_chars || name.starts_with('-') {
        return Err(format!(
            "remote name '{name}' may only contain letters, digits and _ . + @ -, and must not start with '-'"
        ));
    }
    Ok(())
}

fn validate_time(time: &str) -> std::result::Result<(), String> {
    let bad = || format!("schedule time '{time}' must look like HH:MM");
    let (hours, minutes) = time.split_once(':').ok_or_else(bad)?;
    let digits = |s: &str| s.len() == 2 && s.chars().all(|c| c.is_ascii_digit());
    if !digits(hours) || !digits(minutes) {
        return Err(bad());
    }
    let hours: u32 = hours.parse().map_err(|_| bad())?;
    let minutes: u32 = minutes.parse().map_err(|_| bad())?;
    if hours > 23 || minutes > 59 {
        return Err(bad());
    }
    Ok(())
}

fn has_control_chars(text: &str) -> bool {
    text.chars().any(|c| c.is_control())
}

// serde needs functions (not constants) to provide default values.
fn default_true() -> bool {
    true
}
fn default_time() -> String {
    "12:30".to_string()
}
fn default_max_delete() -> u32 {
    100
}
fn default_marker_file() -> String {
    ".nobackup".to_string()
}
fn default_global_patterns() -> Vec<String> {
    ["node_modules", ".venv", "target", "__pycache__"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_template_is_safe_but_not_yet_valid() {
        let job = Job::template("gdrive");
        assert_eq!(job.mode, Mode::Copy);
        assert!(job.enabled && !job.paused);
        assert!(!job.exclude.global_patterns.is_empty());
        assert!(job.validate().is_err(), "no name or source yet");
    }

    use super::*;

    /// A valid job to start from in each test.
    pub(crate) fn sample_job() -> Job {
        Job {
            id: "data".into(),
            name: "Data".into(),
            source: PathBuf::from("/mnt/data"),
            remote: "gdrive".into(),
            destination: "MyLaptop/Data".into(),
            mode: Mode::Copy,
            enabled: true,
            paused: false,
            profile: Profile::Normal,
            max_delete: 100,
            schedule: Schedule::default(),
            exclude: Exclude::default(),
        }
    }

    #[test]
    fn sample_job_is_valid() {
        sample_job().validate().unwrap();
    }

    #[test]
    fn rejects_bad_ids() {
        for id in [
            "",
            "Data",
            "my job",
            "a/b",
            "../x",
            "-x",
            "é",
            &"a".repeat(41),
        ] {
            assert!(validate_id(id).is_err(), "id {id:?} should be rejected");
        }
        for id in ["data", "photos-2", "0"] {
            assert!(validate_id(id).is_ok(), "id {id:?} should be accepted");
        }
    }

    #[test]
    fn rejects_bad_remote_names() {
        for remote in ["", "a:b", "-flag", "a b", "a/b"] {
            let mut job = sample_job();
            job.remote = remote.into();
            assert!(
                job.validate().is_err(),
                "remote {remote:?} should be rejected"
            );
        }
    }

    #[test]
    fn rejects_relative_source_and_empty_destination() {
        let mut job = sample_job();
        job.source = PathBuf::from("relative/dir");
        assert!(job.validate().is_err());

        let mut job = sample_job();
        job.destination = "  ".into();
        assert!(job.validate().is_err());
    }

    #[test]
    fn rejects_bad_times() {
        for time in ["", "7:30", "24:00", "12:60", "12-30", "ab:cd", "12:30:00"] {
            let mut job = sample_job();
            job.schedule.time = time.into();
            assert!(job.validate().is_err(), "time {time:?} should be rejected");
        }
    }

    #[test]
    fn weekly_needs_a_weekday() {
        let mut job = sample_job();
        job.schedule.frequency = Frequency::Weekly;
        assert!(job.validate().is_err());
        job.schedule.weekday = Some(Weekday::Mon);
        assert!(job.validate().is_ok());
    }

    #[test]
    fn rejects_dangerous_exclusions() {
        for path in ["", "/", "..", "/a/../b", "a\nb"] {
            let mut job = sample_job();
            job.exclude.paths = vec![path.into()];
            assert!(job.validate().is_err(), "path {path:?} should be rejected");
        }
        let mut job = sample_job();
        job.exclude.global_patterns = vec!["ok".into(), "bad\npattern".into()];
        assert!(job.validate().is_err());
        let mut job = sample_job();
        job.exclude.marker_file = "dir/.nobackup".into();
        assert!(job.validate().is_err());
    }

    #[test]
    fn max_delete_zero_is_rejected() {
        let mut job = sample_job();
        job.max_delete = 0;
        assert!(job.validate().is_err());
    }
}
