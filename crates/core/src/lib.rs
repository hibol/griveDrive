//! Backup logic shared by `cloudsave-cli` (started by systemd) and the Tauri
//! application. No user interface code belongs here, and no backup logic
//! belongs anywhere else (CLAUDE.md, principle 1).

pub mod app;
pub mod auth;
pub mod config;
pub mod error;
pub mod filters;
pub mod fsutil;
pub mod jobs;
pub mod lock;
pub mod network;
pub mod outcome;
pub mod paths;
pub mod rclone;
pub mod runlog;
pub mod runner;
pub mod scheduler;
pub mod status;

pub use error::{Error, Result};

#[cfg(test)]
mod testutil;
