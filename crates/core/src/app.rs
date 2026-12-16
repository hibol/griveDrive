//! The application name lives here and nowhere else.
//!
//! "cloudsave" is a working name (SPEC.md §1). Every directory, unit name and
//! message that needs the name must read it from this module so that a rename
//! is a one-line change.

/// Name used for XDG directories (`~/.config/<APP_NAME>/`) and systemd units.
pub const APP_NAME: &str = "cloudsave";
