//! Everything that talks to the rclone program.

mod locator;
mod version;

pub use locator::{PathLocator, Rclone, RcloneLocator};
pub use version::{parse_version_output, RcloneVersion, MIN_VERSION};
