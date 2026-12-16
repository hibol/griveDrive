//! First-run checks shown by the wizard and the settings: is rclone usable?

use std::path::PathBuf;

use serde::Serialize;

use crate::rclone::{PathLocator, Rclone};

/// What we know about the rclone installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RcloneInfo {
    pub status: RcloneStatus,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    /// For `too_old` and `unusable`: the sentence to show.
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RcloneStatus {
    Ready,
    NotFound,
    TooOld,
    Unusable,
}

/// Look for rclone (in the `PATH`, then in `configured`) and check its version.
pub fn rclone_info(configured: Option<PathBuf>) -> RcloneInfo {
    use crate::error::Error;
    let locator = PathLocator::from_env(configured);
    match Rclone::detect(&locator) {
        Ok(rclone) => RcloneInfo {
            status: RcloneStatus::Ready,
            path: Some(rclone.binary),
            version: Some(rclone.version.to_string()),
            message: None,
        },
        Err(Error::RcloneNotFound) => RcloneInfo {
            status: RcloneStatus::NotFound,
            path: None,
            version: None,
            message: None,
        },
        Err(error @ Error::RcloneTooOld { .. }) => RcloneInfo {
            status: RcloneStatus::TooOld,
            path: None,
            version: None,
            message: Some(error.to_string()),
        },
        Err(error) => RcloneInfo {
            status: RcloneStatus::Unusable,
            path: None,
            version: None,
            message: Some(error.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_missing_configured_path_is_not_found_or_unusable() {
        // With no rclone in the PATH this is `NotFound`; with one, the real
        // rclone is used. Either way a bogus configured path must not panic.
        let info = rclone_info(Some(Path::new("/nonexistent/rclone").to_path_buf()));
        assert!(matches!(
            info.status,
            RcloneStatus::Ready | RcloneStatus::NotFound | RcloneStatus::Unusable
        ));
    }

    #[test]
    fn a_program_that_is_not_rclone_is_unusable() {
        let info = rclone_info(Some(Path::new("/bin/true").to_path_buf()));
        // Found through the PATH first if rclone exists; otherwise /bin/true is tried.
        if info.status != RcloneStatus::Ready {
            assert_eq!(info.status, RcloneStatus::Unusable);
            assert!(info.message.is_some());
        }
    }
}
