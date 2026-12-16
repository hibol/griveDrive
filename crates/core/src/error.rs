//! The error type of the library.
//!
//! Rust has no exceptions: a function that can fail returns `Result<T, Error>`
//! and the caller decides what to do (see the glossary in docs/ARCHITECTURE.md).

use std::path::PathBuf;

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

    /// Neither XDG variables nor `$HOME` allow us to find the user directories.
    #[error(
        "cannot find the home directory: neither {xdg_var} nor HOME is set to an absolute path"
    )]
    NoHomeDir { xdg_var: &'static str },
}

/// Shortcut used by every function of the library.
pub type Result<T> = std::result::Result<T, Error>;
