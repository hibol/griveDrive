//! Everything that talks to the rclone program.

mod command;
mod locator;
mod log;
mod version;

pub use command::{build_args, RunKind};
pub use locator::{PathLocator, Rclone, RcloneLocator};
pub use log::{parse_line, redact_secrets, LogEvent, Stats, TransferringFile};
pub use version::{parse_version_output, RcloneVersion, MIN_VERSION};
