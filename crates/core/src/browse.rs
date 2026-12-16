//! Looking at folders, for the pickers and the exclusion tree of the window.
//!
//! Everything here only *reads*. Folders are listed one level at a time, on
//! demand, because a data disk can hold millions of files (SPEC.md §5.2).

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::jobs::{validate_remote_name, Exclude};
use crate::outcome::TOKEN_MARKERS;
use crate::paths::AppPaths;
use crate::rclone::Rclone;

/// Names of the sub-folders of `dir`, sorted without regard to case.
///
/// Symbolic links are left out (rclone does not follow them either), and so
/// are names that are not valid UTF-8, which the interface and `config.toml`
/// cannot carry.
pub fn list_dirs(dir: &Path) -> Result<Vec<String>> {
    let entries = fs::read_dir(dir).map_err(|source| Error::Io {
        action: "cannot read the folder",
        path: dir.to_path_buf(),
        source,
    })?;
    let mut names = Vec::new();
    for entry in entries.flatten() {
        // `file_type` does not follow links: a link to a folder is not a folder here.
        let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
        if let (true, Some(name)) = (is_dir, entry.file_name().to_str()) {
            names.push(name.to_string());
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    Ok(names)
}

/// Why a folder is left out of the backup without being ticked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoExclusion {
    /// It contains the marker file (`.nobackup`).
    Marker,
    /// It contains `CACHEDIR.TAG` and cache exclusion is on.
    CacheTag,
    /// Its name matches a global pattern (`node_modules`, `*.tmp`...).
    Pattern,
}

/// One sub-folder of the source, as the exclusion tree shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SourceDir {
    pub name: String,
    pub auto_excluded: Option<AutoExclusion>,
}

/// Sub-folders of `source` + `relative` (like `/Videos/raw`; empty for the root).
pub fn list_source_dirs(
    source: &Path,
    relative: &str,
    exclude: &Exclude,
) -> Result<Vec<SourceDir>> {
    let dir = resolve_relative(source, relative)?;
    let mut result = Vec::new();
    for name in list_dirs(&dir)? {
        let child = dir.join(&name);
        let auto_excluded =
            if !exclude.marker_file.is_empty() && child.join(&exclude.marker_file).exists() {
                Some(AutoExclusion::Marker)
            } else if exclude.exclude_caches && child.join("CACHEDIR.TAG").exists() {
                Some(AutoExclusion::CacheTag)
            } else if exclude
                .global_patterns
                .iter()
                .any(|pattern| glob_matches(pattern, &name))
            {
                Some(AutoExclusion::Pattern)
            } else {
                None
            };
        result.push(SourceDir {
            name,
            auto_excluded,
        });
    }
    Ok(result)
}

/// `source` + a path typed like `/a/b`, refusing anything that could leave `source`.
pub fn resolve_relative(source: &Path, relative: &str) -> Result<PathBuf> {
    if relative.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidPath("it contains a control character".into()));
    }
    let mut dir = source.to_path_buf();
    for part in relative.split('/').filter(|p| !p.is_empty()) {
        // Only plain names: no ".", no "..".
        if matches!(
            Path::new(part).components().next(),
            Some(Component::Normal(_))
        ) && Path::new(part).components().count() == 1
        {
            dir.push(part);
        } else {
            return Err(Error::InvalidPath(format!("'{part}' is not a folder name")));
        }
    }
    Ok(dir)
}

/// Does a global pattern (`node_modules`, `*.tmp`, `build/`) match this folder
/// name? Only `*` and `?` are understood; a pattern with a `/` inside is not
/// matched. This is an *indication* for the tree: rclone does the real work.
pub fn glob_matches(pattern: &str, name: &str) -> bool {
    let pattern = pattern.strip_suffix('/').unwrap_or(pattern);
    if pattern.is_empty() || pattern.contains('/') {
        return false;
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    glob_from(&p, &n)
}

fn glob_from(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|skip| glob_from(rest, &name[skip..])),
        Some(('?', rest)) => !name.is_empty() && glob_from(rest, &name[1..]),
        Some((c, rest)) => name.first() == Some(c) && glob_from(rest, &name[1..]),
    }
}

/// Result of [`dir_size`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SizeEstimate {
    pub bytes: u64,
    pub files: u64,
    /// `false` when we stopped early (time budget or cancel): the real size is larger.
    pub complete: bool,
}

/// Add up the size of the files under `dir`, without following links.
/// Stops after `budget` (or when `cancel` becomes true) and says so.
pub fn dir_size(dir: &Path, cancel: &AtomicBool, budget: Duration) -> SizeEstimate {
    let deadline = Instant::now() + budget;
    let mut estimate = SizeEstimate {
        bytes: 0,
        files: 0,
        complete: true,
    };
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue; // unreadable folder: skipped, like rclone would
        };
        for entry in entries.flatten() {
            if cancel.load(Ordering::Relaxed) || Instant::now() > deadline {
                estimate.complete = false;
                return estimate;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                estimate.bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
                estimate.files += 1;
            }
        }
    }
    estimate
}

/// One line of `rclone lsjson`; only what we read.
#[derive(Deserialize)]
struct LsEntry {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "IsDir")]
    is_dir: bool,
}

/// Names of the folders at `path` on `remote` (`rclone lsjson --dirs-only`).
///
/// A folder that does not exist gives an empty list: the destination of a
/// first backup does not exist yet and rclone creates it at the first run.
pub fn list_remote_dirs(
    rclone: &Rclone,
    paths: &AppPaths,
    remote: &str,
    path: &str,
) -> Result<Vec<String>> {
    validate_remote_name(remote).map_err(Error::Rclone)?;
    if path.chars().any(|c| c.is_control()) || path.split('/').any(|part| part == "..") {
        return Err(Error::InvalidPath(format!("{path:?} is not allowed")));
    }
    let output = Command::new(&rclone.binary)
        .arg("lsjson")
        .arg("--dirs-only")
        .arg("--no-modtime")
        .arg("--no-mimetype")
        .arg("--retries")
        .arg("1")
        // Do not leave the window waiting for minutes when the network is down.
        .args(["--contimeout", "10s", "--timeout", "20s"])
        .arg("--config")
        .arg(paths.rclone_conf())
        .arg(format!("{remote}:{path}"))
        .stdin(Stdio::null())
        .output()
        .map_err(|source| Error::Io {
            action: "cannot run",
            path: rclone.binary.clone(),
            source,
        })?;

    if !output.status.success() {
        // Exit code 3 is "directory not found".
        if output.status.code() == Some(3) {
            return Ok(Vec::new());
        }
        return Err(classify_failure(&String::from_utf8_lossy(&output.stderr)));
    }
    let entries: Vec<LsEntry> = serde_json::from_slice(&output.stdout)
        .map_err(|e| Error::Rclone(format!("unreadable folder list: {e}")))?;
    let mut names: Vec<String> = entries
        .into_iter()
        .filter(|e| e.is_dir)
        .map(|e| e.name)
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    Ok(names)
}

/// Turn the stderr of a failed rclone command into an error without secrets.
pub(crate) fn classify_failure(stderr: &str) -> Error {
    let lower = stderr.to_lowercase();
    if TOKEN_MARKERS.iter().any(|m| lower.contains(m)) {
        return Error::TokenExpired;
    }
    let last_line = stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("rclone failed");
    Error::Rclone(crate::rclone::redact_secrets(last_line.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn make(dir: &Path, names: &[&str]) {
        for name in names {
            fs::create_dir_all(dir.join(name)).unwrap();
        }
    }

    #[test]
    fn lists_folders_sorted_ignoring_case_and_skips_files_and_links() {
        let tmp = tempfile::tempdir().unwrap();
        make(tmp.path(), &["beta", "Alpha", "été", "with space", "[x]"]);
        fs::write(tmp.path().join("file.txt"), "x").unwrap();
        symlink(tmp.path().join("beta"), tmp.path().join("link")).unwrap();
        let names = list_dirs(tmp.path()).unwrap();
        assert_eq!(names, ["[x]", "Alpha", "beta", "with space", "été"]);
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        assert!(list_dirs(Path::new("/nonexistent/folder")).is_err());
    }

    #[test]
    fn relative_paths_cannot_leave_the_source() {
        let tmp = tempfile::tempdir().unwrap();
        make(tmp.path(), &["a/b"]);
        let exclude = Exclude::default();
        let names = list_source_dirs(tmp.path(), "/a", &exclude).unwrap();
        assert_eq!(names[0].name, "b");
        assert!(list_source_dirs(tmp.path(), "/a/../..", &exclude).is_err());
        assert!(list_source_dirs(tmp.path(), "/./a", &exclude).is_err());
        assert!(list_source_dirs(tmp.path(), "/a\n", &exclude).is_err());
        // The root can be written in several ways.
        for root in ["", "/", "//"] {
            assert_eq!(
                list_source_dirs(tmp.path(), root, &exclude).unwrap().len(),
                1
            );
        }
    }

    #[test]
    fn marks_the_folders_excluded_automatically() {
        let tmp = tempfile::tempdir().unwrap();
        make(
            tmp.path(),
            &["plain", "marked", "cache", "node_modules", "build.tmp"],
        );
        fs::write(tmp.path().join("marked/.nobackup"), "").unwrap();
        fs::write(tmp.path().join("cache/CACHEDIR.TAG"), "").unwrap();
        let exclude = Exclude {
            global_patterns: vec!["node_modules".into(), "*.tmp".into()],
            ..Exclude::default()
        };
        let found: Vec<(String, Option<AutoExclusion>)> =
            list_source_dirs(tmp.path(), "", &exclude)
                .unwrap()
                .into_iter()
                .map(|d| (d.name, d.auto_excluded))
                .collect();
        let state = |name: &str| found.iter().find(|(n, _)| n == name).unwrap().1;
        assert_eq!(state("plain"), None);
        assert_eq!(state("marked"), Some(AutoExclusion::Marker));
        assert_eq!(state("cache"), Some(AutoExclusion::CacheTag));
        assert_eq!(state("node_modules"), Some(AutoExclusion::Pattern));
        assert_eq!(state("build.tmp"), Some(AutoExclusion::Pattern));

        // Cache exclusion can be turned off.
        let no_caches = Exclude {
            exclude_caches: false,
            ..exclude
        };
        let again = list_source_dirs(tmp.path(), "", &no_caches).unwrap();
        assert_eq!(
            again
                .iter()
                .find(|d| d.name == "cache")
                .unwrap()
                .auto_excluded,
            None
        );
    }

    #[test]
    fn glob_matching_basics() {
        assert!(glob_matches("node_modules", "node_modules"));
        assert!(!glob_matches("node_modules", "node_modules2"));
        assert!(glob_matches("*.tmp", "a.tmp"));
        assert!(glob_matches("*.tmp", ".tmp"));
        assert!(!glob_matches("*.tmp", "a.tmpx"));
        assert!(glob_matches("a?c", "abc"));
        assert!(!glob_matches("a?c", "ac"));
        assert!(glob_matches("build/", "build")); // "folders only" still names a folder
        assert!(!glob_matches("a/b", "b"));
        assert!(!glob_matches("", "x"));
        assert!(glob_matches("*", "anything"));
    }

    #[test]
    fn size_adds_files_in_sub_folders_and_ignores_links() {
        let tmp = tempfile::tempdir().unwrap();
        make(tmp.path(), &["a/b"]);
        fs::write(tmp.path().join("one"), vec![0u8; 100]).unwrap();
        fs::write(tmp.path().join("a/two"), vec![0u8; 20]).unwrap();
        fs::write(tmp.path().join("a/b/three"), vec![0u8; 3]).unwrap();
        symlink(tmp.path().join("one"), tmp.path().join("a/link")).unwrap();
        let cancel = AtomicBool::new(false);
        let size = dir_size(tmp.path(), &cancel, Duration::from_secs(5));
        assert_eq!(
            size,
            SizeEstimate {
                bytes: 123,
                files: 3,
                complete: true
            }
        );
    }

    #[test]
    fn size_stops_when_cancelled_or_out_of_time() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("one"), "x").unwrap();
        let cancelled = AtomicBool::new(true);
        assert!(!dir_size(tmp.path(), &cancelled, Duration::from_secs(5)).complete);
        let free = AtomicBool::new(false);
        assert!(!dir_size(tmp.path(), &free, Duration::ZERO).complete);
    }

    #[test]
    fn failures_are_classified_without_secrets() {
        let revoked = "Failed to ls: Error 401: Invalid Credentials, authError";
        assert!(matches!(classify_failure(revoked), Error::TokenExpired));
        let other = "Failed: something broke client_secret=abc123";
        match classify_failure(other) {
            Error::Rclone(text) => assert!(!text.contains("abc123"), "{text}"),
            _ => panic!("expected an rclone error"),
        }
    }
}
