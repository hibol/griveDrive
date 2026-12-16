//! Backup logic shared by `cloudsave-cli` (started by systemd) and the Tauri
//! application. No user interface code belongs here, and no backup logic
//! belongs anywhere else (CLAUDE.md, principle 1).

pub mod app;
pub mod error;
pub mod fsutil;
pub mod paths;

pub use error::{Error, Result};
