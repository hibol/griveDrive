//! Where our files live, following the XDG conventions (SPEC.md §4.3).
//!
//! Nothing in the project hard-codes a user name or a machine path. Tests build
//! an `AppPaths` pointing at a temporary directory with [`AppPaths::with_roots`].

use std::path::{Path, PathBuf};

use crate::app::APP_NAME;
use crate::error::{Error, Result};

/// All the locations used by the application, computed once.
#[derive(Debug, Clone)]
pub struct AppPaths {
    /// `~/.config` (the XDG config home, shared with other programs)
    config_root: PathBuf,
    /// `~/.config/cloudsave`
    config_dir: PathBuf,
    /// `~/.local/state/cloudsave`
    state_dir: PathBuf,
}

impl AppPaths {
    /// Real locations, read from the environment of the running process.
    pub fn from_env() -> Result<Self> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Same as [`from_env`](Self::from_env) but the environment is a function
    /// we are given. This only exists so tests can fake `$HOME` without touching
    /// the real (process-wide) environment.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let home = absolute(get("HOME"));
        let config_root = match absolute(get("XDG_CONFIG_HOME")) {
            Some(dir) => dir,
            None => home
                .clone()
                .ok_or(Error::NoHomeDir {
                    xdg_var: "XDG_CONFIG_HOME",
                })?
                .join(".config"),
        };
        let state_root = match absolute(get("XDG_STATE_HOME")) {
            Some(dir) => dir,
            None => home
                .ok_or(Error::NoHomeDir {
                    xdg_var: "XDG_STATE_HOME",
                })?
                .join(".local/state"),
        };
        Ok(Self::with_roots(&config_root, &state_root))
    }

    /// Build from two explicit root directories (the XDG "config" and "state"
    /// homes). The application folder is appended to each.
    pub fn with_roots(config_root: &Path, state_root: &Path) -> Self {
        Self {
            config_root: config_root.to_path_buf(),
            config_dir: config_root.join(APP_NAME),
            state_dir: state_root.join(APP_NAME),
        }
    }

    /// Where systemd looks for user units: `~/.config/systemd/user`.
    pub fn systemd_user_dir(&self) -> PathBuf {
        self.config_root.join("systemd").join("user")
    }

    /// `~/.config/autostart/<app>.desktop`: starts the application at login.
    pub fn autostart_file(&self) -> PathBuf {
        self.config_root
            .join("autostart")
            .join(format!("{APP_NAME}.desktop"))
    }

    /// `config.toml`: jobs and settings.
    pub fn config_file(&self) -> PathBuf {
        self.config_dir.join("config.toml")
    }

    /// The dedicated `rclone.conf` (mode 0600). Never the user's own one.
    pub fn rclone_conf(&self) -> PathBuf {
        self.config_dir.join("rclone.conf")
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }

    /// `status.json`: current state of every job.
    pub fn status_file(&self) -> PathBuf {
        self.state_dir.join("status.json")
    }

    /// Lock protecting read-modify-write cycles of `status.json`.
    pub fn status_lock_file(&self) -> PathBuf {
        self.state_dir.join("status.lock")
    }

    /// Generated rclone filter file of a job (an internal detail).
    pub fn filter_file(&self, job_id: &str) -> PathBuf {
        self.state_dir.join("jobs").join(format!("{job_id}.filter"))
    }

    /// Lock held while a job is running.
    pub fn job_lock_file(&self, job_id: &str) -> PathBuf {
        self.state_dir.join(format!("{job_id}.lock"))
    }

    /// Folder holding the run logs.
    pub fn log_dir(&self) -> PathBuf {
        self.state_dir.join("logs")
    }

    /// Log file of one run; `date` looks like `2026-12-16`.
    pub fn log_file(&self, job_id: &str, date: &str) -> PathBuf {
        self.log_dir().join(format!("{job_id}-{date}.log"))
    }
}

/// XDG says a relative or empty path in these variables must be ignored.
fn absolute(value: Option<String>) -> Option<PathBuf> {
    let path = PathBuf::from(value?);
    if path.is_absolute() {
        Some(path)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_env(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        let pairs = pairs.to_vec();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn defaults_come_from_home() {
        let paths = AppPaths::from_lookup(fake_env(&[("HOME", "/home/someone")])).unwrap();
        assert_eq!(
            paths.config_file(),
            Path::new("/home/someone/.config/cloudsave/config.toml")
        );
        assert_eq!(
            paths.status_file(),
            Path::new("/home/someone/.local/state/cloudsave/status.json")
        );
    }

    #[test]
    fn xdg_variables_win_over_home() {
        let paths = AppPaths::from_lookup(fake_env(&[
            ("HOME", "/home/someone"),
            ("XDG_CONFIG_HOME", "/cfg"),
            ("XDG_STATE_HOME", "/state"),
        ]))
        .unwrap();
        assert_eq!(paths.rclone_conf(), Path::new("/cfg/cloudsave/rclone.conf"));
        assert_eq!(
            paths.job_lock_file("data"),
            Path::new("/state/cloudsave/data.lock")
        );
    }

    #[test]
    fn relative_xdg_values_are_ignored() {
        let paths = AppPaths::from_lookup(fake_env(&[
            ("HOME", "/home/someone"),
            ("XDG_CONFIG_HOME", "relative/dir"),
            ("XDG_STATE_HOME", ""),
        ]))
        .unwrap();
        assert!(paths.config_file().starts_with("/home/someone/.config"));
        assert!(paths
            .status_file()
            .starts_with("/home/someone/.local/state"));
    }

    #[test]
    fn missing_home_is_an_error() {
        assert!(AppPaths::from_lookup(fake_env(&[])).is_err());
    }

    #[test]
    fn systemd_units_go_in_the_user_unit_folder() {
        let paths = AppPaths::with_roots(Path::new("/c"), Path::new("/s"));
        assert_eq!(paths.systemd_user_dir(), Path::new("/c/systemd/user"));
    }

    #[test]
    fn per_job_files_use_the_job_id() {
        let paths = AppPaths::with_roots(Path::new("/c"), Path::new("/s"));
        assert_eq!(
            paths.filter_file("data"),
            Path::new("/s/cloudsave/jobs/data.filter")
        );
        assert_eq!(
            paths.log_file("data", "2026-12-16"),
            Path::new("/s/cloudsave/logs/data-2026-12-16.log")
        );
    }
}
