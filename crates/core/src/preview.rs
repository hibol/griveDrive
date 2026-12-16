//! The "what would happen" preview (`--dry-run`) shown before a job is
//! activated (SPEC.md §5.2, wizard last step).
//!
//! It runs the very same `run_job` as a real backup, with
//! [`RunKind::DryRun`]: same safety checks, same filters, same rclone.
//! Nothing is copied or deleted, and `status.json` is left alone.

use std::path::PathBuf;

use serde::Serialize;

use crate::error::Result;
use crate::jobs::Job;
use crate::network::{NetworkManagerMetered, TcpNetworkCheck};
use crate::paths::AppPaths;
use crate::rclone::{build_args, PathLocator, RunKind};
use crate::runner::{run_job, NotRunReason, RunContext, RunResult};
use crate::status::{ErrorInfo, ErrorKind, RunState};

/// How the preview ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PreviewStatus {
    Done,
    /// No network: nothing could be compared.
    Offline,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sample {
    /// `copy` or `delete`.
    pub action: String,
    pub object: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub status: PreviewStatus,
    pub would_copy_files: u64,
    pub would_copy_bytes: u64,
    pub would_delete_files: u64,
    /// A few examples (not the whole list).
    pub samples: Vec<Sample>,
    /// Files rclone could not read even in a dry run.
    pub file_errors: u64,
    pub error: Option<ErrorInfo>,
}

impl Preview {
    fn empty(status: PreviewStatus) -> Self {
        Preview {
            status,
            would_copy_files: 0,
            would_copy_bytes: 0,
            would_delete_files: 0,
            samples: Vec::new(),
            file_errors: 0,
            error: None,
        }
    }

    fn failed(error: ErrorInfo) -> Self {
        Preview {
            error: Some(error),
            ..Self::empty(PreviewStatus::Failed)
        }
    }
}

/// Run the preview of a job (which need not be saved yet).
pub fn run_preview(paths: &AppPaths, rclone_path: Option<PathBuf>, job: &Job) -> Result<Preview> {
    let locator = PathLocator::from_env(rclone_path);
    let network = TcpNetworkCheck::google_drive();
    let ctx = RunContext {
        paths,
        locator: &locator,
        network: &network,
        metered: &NetworkManagerMetered,
    };
    Ok(match run_job(&ctx, job, RunKind::DryRun)? {
        RunResult::AlreadyRunning => Preview::failed(ErrorInfo {
            kind: ErrorKind::Internal,
            message: "a backup of this job is running right now".to_string(),
        }),
        RunResult::NotRun(NotRunReason::Offline) => Preview::empty(PreviewStatus::Offline),
        // Disabled / paused / metered do not apply to a dry run; if one ever
        // does, say so instead of showing an empty "success".
        RunResult::NotRun(reason) => Preview::failed(ErrorInfo {
            kind: ErrorKind::Internal,
            message: format!("the preview was not run ({reason:?})"),
        }),
        RunResult::Failed(error) => Preview::failed(error),
        RunResult::Finished { outcome, summary } => {
            if outcome.state == RunState::Error {
                let error = outcome.error.unwrap_or(ErrorInfo {
                    kind: ErrorKind::Rclone,
                    message: "the preview failed".to_string(),
                });
                return Ok(Preview::failed(error));
            }
            Preview {
                status: PreviewStatus::Done,
                would_copy_files: summary.would_copy_files,
                would_copy_bytes: summary.would_copy_bytes,
                would_delete_files: summary.would_delete_files,
                samples: summary
                    .samples
                    .iter()
                    .map(|(action, object)| Sample {
                        action: action.clone(),
                        object: object.clone(),
                    })
                    .collect(),
                file_errors: summary.file_error_count,
                error: None,
            }
        }
    })
}

/// The rclone command a job runs, for the read-only "Advanced" panel
/// (SPEC.md §5.3). Arguments with spaces are shown quoted, which is only for
/// reading: the program never goes through a shell.
pub fn command_line(paths: &AppPaths, job: &Job) -> String {
    let mut parts = vec!["rclone".to_string()];
    parts.extend(build_args(job, paths, RunKind::Real).iter().map(|arg| {
        let text = arg.to_string_lossy().into_owned();
        if text.is_empty() || text.contains(|c: char| c.is_whitespace() || "\"'\\$`".contains(c)) {
            format!("'{}'", text.replace('\'', "'\\''"))
        } else {
            text
        }
    }));
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        toml::from_str(
            "id = \"a\"\nname = \"A\"\nsource = \"/my data\"\nremote = \"gdrive\"\ndestination = \"B\"\n",
        )
        .unwrap()
    }

    #[test]
    fn the_command_is_readable_and_quotes_spaces() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::with_roots(&dir.path().join("c"), &dir.path().join("s"));
        let text = command_line(&paths, &job());
        assert!(
            text.starts_with("rclone copy '/my data' gdrive:B"),
            "{text}"
        );
        assert!(text.contains("--config"));
        assert!(!text.contains("client_secret"));
    }
}
