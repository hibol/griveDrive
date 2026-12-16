//! rclone version parsing and the minimum version check (SPEC.md §4.11).

use std::fmt;

/// Oldest rclone we support: the one shipped by LMDE 6 and 7 (docs/spikes.md §4).
pub const MIN_VERSION: RcloneVersion = RcloneVersion {
    major: 1,
    minor: 60,
    patch: 1,
};

/// `major.minor.patch`. The derived ordering compares the fields in order,
/// which is exactly how version numbers compare.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RcloneVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl fmt::Display for RcloneVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl RcloneVersion {
    pub fn is_supported(&self) -> bool {
        *self >= MIN_VERSION
    }
}

/// Read the version from the output of `rclone version`.
///
/// The first line looks like `rclone v1.60.1-DEV` or `rclone v1.67.0-beta.7800.abc`:
/// everything after the third number (`-DEV`, `-beta...`) is ignored.
pub fn parse_version_output(output: &str) -> Option<RcloneVersion> {
    let first_line = output.lines().next()?;
    let token = first_line.split_whitespace().nth(1)?;
    let numbers = token.strip_prefix('v')?;
    let mut parts = numbers.splitn(3, '.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch_text = parts.next()?;
    let digits: String = patch_text
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let patch = digits.parse().ok()?;
    Some(RcloneVersion {
        major,
        minor,
        patch,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(major: u32, minor: u32, patch: u32) -> RcloneVersion {
        RcloneVersion {
            major,
            minor,
            patch,
        }
    }

    #[test]
    fn parses_the_real_debian_output() {
        let output =
            "rclone v1.60.1-DEV\n- os/version: debian 13.2 (64 bit)\n- go/version: go1.23.2\n";
        assert_eq!(parse_version_output(output), Some(v(1, 60, 1)));
    }

    #[test]
    fn parses_release_and_beta_versions() {
        assert_eq!(parse_version_output("rclone v1.76.1\n"), Some(v(1, 76, 1)));
        assert_eq!(
            parse_version_output("rclone v1.67.0-beta.7800.abc123\n"),
            Some(v(1, 67, 0))
        );
    }

    #[test]
    fn rejects_garbage() {
        for output in [
            "",
            "hello",
            "rclone 1.60.1",
            "rclone v1.60\n",
            "rclone vX.Y.Z",
        ] {
            assert_eq!(parse_version_output(output), None, "{output:?}");
        }
    }

    #[test]
    fn minimum_version_is_enforced() {
        assert!(v(1, 60, 1).is_supported());
        assert!(v(1, 76, 1).is_supported());
        assert!(v(2, 0, 0).is_supported());
        assert!(!v(1, 60, 0).is_supported());
        assert!(!v(1, 59, 9).is_supported());
        assert!(v(1, 100, 0) > v(1, 9, 0), "compared as numbers, not text");
    }
}
