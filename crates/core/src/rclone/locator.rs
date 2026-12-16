//! Finding the rclone binary and checking that it is recent enough.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::version::{parse_version_output, RcloneVersion, MIN_VERSION};
use crate::error::{Error, Result};

/// Where to look for rclone. A trait (an "interface") so that a bundled binary
/// can be added later without touching the callers (CLAUDE.md, "partage futur").
pub trait RcloneLocator {
    /// Path of an rclone executable, if one is found.
    fn locate(&self) -> Option<PathBuf>;
}

/// v1 implementation: the `PATH`, then a path chosen in the settings.
pub struct PathLocator {
    /// Value of the `PATH` variable (passed in so tests need not touch the environment).
    pub path_var: Option<String>,
    /// Optional path configured by the user.
    pub configured: Option<PathBuf>,
}

impl PathLocator {
    pub fn from_env(configured: Option<PathBuf>) -> Self {
        Self {
            path_var: std::env::var("PATH").ok(),
            configured,
        }
    }
}

impl RcloneLocator for PathLocator {
    fn locate(&self) -> Option<PathBuf> {
        if let Some(path_var) = &self.path_var {
            for dir in std::env::split_paths(path_var) {
                let candidate = dir.join("rclone");
                if is_executable_file(&candidate) {
                    return Some(candidate);
                }
            }
        }
        self.configured
            .clone()
            .filter(|path| is_executable_file(path))
    }
}

fn is_executable_file(path: &Path) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// A usable rclone: found, and recent enough.
#[derive(Debug, Clone)]
pub struct Rclone {
    pub binary: PathBuf,
    pub version: RcloneVersion,
}

impl Rclone {
    /// Locate rclone, run `rclone version` and enforce the minimum version.
    pub fn detect(locator: &dyn RcloneLocator) -> Result<Self> {
        let binary = locator.locate().ok_or(Error::RcloneNotFound)?;
        Self::check(binary)
    }

    /// Same checks for an explicit path.
    pub fn check(binary: PathBuf) -> Result<Self> {
        // No shell: the program and its argument are passed separately.
        let output = Command::new(&binary)
            .arg("version")
            .output()
            .map_err(|source| Error::Io {
                action: "cannot run",
                path: binary.clone(),
                source,
            })?;
        let text = String::from_utf8_lossy(&output.stdout);
        let version = parse_version_output(&text).ok_or_else(|| Error::RcloneUnusable {
            path: binary.clone(),
        })?;
        if !version.is_supported() {
            return Err(Error::RcloneTooOld {
                found: version,
                required: MIN_VERSION,
            });
        }
        Ok(Self { binary, version })
    }

    /// Backend type of a remote (`drive`, `local`...), if it is defined in
    /// `config`. Uses `rclone listremotes --long`, which prints only names and
    /// types. We never use `rclone config show`: it prints secrets in clear
    /// (docs/spikes.md §2.2).
    pub fn remote_type(&self, config: &Path, remote: &str) -> Option<String> {
        let output = Command::new(&self.binary)
            .arg("listremotes")
            .arg("--long")
            .arg("--config")
            .arg(config)
            .output()
            .ok()?;
        parse_remote_type(&String::from_utf8_lossy(&output.stdout), remote)
    }
}

/// Find `remote` in the output of `listremotes --long` (lines like `gd:   drive`).
fn parse_remote_type(output: &str, remote: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let (name, kind) = line.split_once(':')?;
        (name == remote).then(|| kind.trim().to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fake_rclone(dir: &Path, script_body: &str) -> PathBuf {
        let path = dir.join("rclone");
        fs::write(&path, format!("#!/bin/sh\n{script_body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// `Rclone::check`, retried while Linux answers "Text file busy".
    ///
    /// That error is a test-only race: another test thread forked while our
    /// freshly written script was still open for writing. It resolves itself
    /// within milliseconds.
    fn check_retrying(binary: PathBuf) -> Result<Rclone> {
        let mut attempts_left = 50;
        loop {
            match Rclone::check(binary.clone()) {
                Err(Error::Io { source, .. })
                    if source.kind() == std::io::ErrorKind::ExecutableFileBusy
                        && attempts_left > 0 =>
                {
                    attempts_left -= 1;
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                other => return other,
            }
        }
    }

    #[test]
    fn reads_remote_types_from_listremotes_output() {
        let output = "fake: local\ngd:   drive\n";
        assert_eq!(parse_remote_type(output, "gd").as_deref(), Some("drive"));
        assert_eq!(parse_remote_type(output, "fake").as_deref(), Some("local"));
        assert_eq!(parse_remote_type(output, "other"), None);
        assert_eq!(parse_remote_type("", "gd"), None);
    }

    #[test]
    fn finds_rclone_in_path_and_skips_non_executables() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        // Present but not executable: must be skipped.
        fs::write(first.path().join("rclone"), "not executable").unwrap();
        let expected = fake_rclone(second.path(), "echo");
        let locator = PathLocator {
            path_var: Some(format!(
                "{}:{}",
                first.path().display(),
                second.path().display()
            )),
            configured: None,
        };
        assert_eq!(locator.locate(), Some(expected));
    }

    #[test]
    fn falls_back_to_the_configured_path() {
        let dir = tempfile::tempdir().unwrap();
        let expected = fake_rclone(dir.path(), "echo");
        let locator = PathLocator {
            path_var: Some("/nonexistent".into()),
            configured: Some(expected.clone()),
        };
        assert_eq!(locator.locate(), Some(expected));
    }

    #[test]
    fn nothing_found_is_none() {
        let locator = PathLocator {
            path_var: Some("/nonexistent".into()),
            configured: None,
        };
        assert_eq!(locator.locate(), None);
    }

    #[test]
    fn accepts_a_recent_enough_binary() {
        let dir = tempfile::tempdir().unwrap();
        let binary = fake_rclone(dir.path(), "echo 'rclone v1.70.0'");
        let rclone = check_retrying(binary).unwrap();
        assert_eq!(rclone.version.to_string(), "1.70.0");
    }

    #[test]
    fn rejects_an_old_binary_with_a_helpful_message() {
        let dir = tempfile::tempdir().unwrap();
        let binary = fake_rclone(dir.path(), "echo 'rclone v1.50.0'");
        let message = check_retrying(binary).unwrap_err().to_string();
        assert!(
            message.contains("1.50.0") && message.contains("1.60.1"),
            "{message}"
        );
        assert!(message.contains("rclone.org"), "{message}");
    }

    #[test]
    fn rejects_something_that_is_not_rclone() {
        let dir = tempfile::tempdir().unwrap();
        let binary = fake_rclone(dir.path(), "echo 'hello'");
        assert!(matches!(
            check_retrying(binary),
            Err(Error::RcloneUnusable { .. })
        ));
    }

    #[test]
    fn detect_reports_a_missing_rclone() {
        let locator = PathLocator {
            path_var: Some("/nonexistent".into()),
            configured: None,
        };
        assert!(matches!(
            Rclone::detect(&locator),
            Err(Error::RcloneNotFound)
        ));
    }
}
