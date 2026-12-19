//! The error type of the library.
//!
//! Rust has no exceptions: a function that can fail returns `Result<T, Error>`
//! and the caller decides what to do (see the glossary in docs/ARCHITECTURE.md).

use std::path::PathBuf;

use crate::rclone::RcloneVersion;

/// Everything that can go wrong inside `cloudsave-core`.
///
/// `#[derive(thiserror::Error)]` generates the boilerplate that makes this a
/// standard error type; the text after `#[error(...)]` is the message shown to
/// people. Messages must never contain secrets (CLAUDE.md, principle 4).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file or directory operation failed. `path` says which one.
    #[error("{action} {path}: {source}")]
    Io {
        action: &'static str,
        path: PathBuf,
        source: std::io::Error,
    },

    /// `config.toml` exists but cannot be understood.
    #[error("invalid configuration file {path}: {message}")]
    ConfigParse { path: PathBuf, message: String },

    /// The configuration can be read but a value is not acceptable.
    #[error("invalid configuration: {0}")]
    ConfigInvalid(String),

    /// No rclone executable could be found.
    #[error(
        "rclone was not found. Install it (https://rclone.org/install/) and make sure the 'rclone' command is in your PATH"
    )]
    RcloneNotFound,

    /// rclone is installed but older than what we need.
    #[error(
        "rclone {found} is too old: version {required} or newer is required. See https://rclone.org/install/ to install a recent version"
    )]
    RcloneTooOld {
        found: RcloneVersion,
        required: RcloneVersion,
    },

    /// The file answers to `rclone version` with something we cannot read.
    #[error("{path} does not look like a working rclone (unreadable 'version' output)")]
    RcloneUnusable { path: PathBuf },

    /// systemd (the user session) cannot be used. v1 does not work without it.
    #[error("systemd is not available: {0}")]
    SystemdUnavailable(String),

    /// A systemd operation failed, or was refused for safety.
    #[error("systemd: {0}")]
    Systemd(String),

    /// The autostart entry could not be written, or was refused for safety.
    #[error("autostart: {0}")]
    Autostart(String),

    /// A backup could not be started from the application.
    #[error("cannot start {program}: {source}")]
    Launch {
        program: String,
        source: std::io::Error,
    },

    /// A running backup could not be asked to stop.
    #[error("cannot stop the backup: {0}")]
    Stop(String),

    /// No job has this id.
    #[error("no job named '{0}'")]
    UnknownJob(String),

    /// A path given by the interface is not acceptable (relative, `..`...).
    #[error("invalid path: {0}")]
    InvalidPath(String),

    /// The Google token expired or was revoked: the person must reconnect.
    #[error("access to Google Drive expired or was revoked: reconnect your account")]
    TokenExpired,

    /// An rclone command (not a backup run) failed. The text has no secret.
    #[error("rclone: {0}")]
    Rclone(String),

    /// Connecting to the Google account failed. The message never holds a secret.
    #[error("authorization failed: {0}")]
    Auth(String),

    /// Neither XDG variables nor `$HOME` allow us to find the user directories.
    #[error(
        "cannot find the home directory: neither {xdg_var} nor HOME is set to an absolute path"
    )]
    NoHomeDir { xdg_var: &'static str },
}

/// Shortcut used by every function of the library.
pub type Result<T> = std::result::Result<T, Error>;
