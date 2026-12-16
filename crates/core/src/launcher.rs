//! Start a backup from the application ("Back up now").
//!
//! The application never runs rclone itself (CLAUDE.md, principle 1): it starts
//! the same `cloudsave-cli run <job>` that systemd starts. The backup therefore
//! carries on if the application is closed, and it takes the same job lock, so
//! pressing the button during a scheduled run is harmless (the CLI exits with
//! "already running").

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::app::CLI_BINARY_NAME;
use crate::error::{Error, Result};

/// The CLI is installed in the same folder as the application program
/// (`/usr/bin` for the .deb, `target/debug` during development).
pub fn cli_path_next_to(app_exe: &Path) -> PathBuf {
    app_exe.with_file_name(CLI_BINARY_NAME)
}

/// Start `<cli> run <job_id>` in the background and return immediately.
///
/// The CLI prints its progress on the terminal and in the log files; here
/// nobody reads the terminal, so its output is dropped.
pub fn spawn_run(cli_path: &Path, job_id: &str) -> Result<()> {
    let mut child = Command::new(cli_path)
        .arg("run")
        .arg(job_id)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| Error::Launch {
            program: cli_path.display().to_string(),
            source,
        })?;
    // A finished child stays in the process table (a "zombie") until someone
    // waits for it. A short-lived thread does that and then ends.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Open an address in the default browser (`xdg-open`).
///
/// Only the local address rclone gives for the Google sign-in is accepted
/// (`http://127.0.0.1:<port>/...`): this function must not become a way to
/// open anything else.
pub fn open_local_url(url: &str) -> Result<()> {
    if !is_local_url(url) {
        return Err(Error::InvalidPath(format!("refusing to open {url:?}")));
    }
    let mut child = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|source| Error::Launch {
            program: "xdg-open".to_string(),
            source,
        })?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn is_local_url(url: &str) -> bool {
    let rest = url
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| url.strip_prefix("http://localhost:"));
    match rest {
        Some(rest) => {
            let port: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            !port.is_empty() && !url.chars().any(|c| c.is_control() || c.is_whitespace())
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn the_cli_lives_next_to_the_application() {
        assert_eq!(
            cli_path_next_to(Path::new("/usr/bin/cloudsave")),
            PathBuf::from("/usr/bin/cloudsave-cli")
        );
    }

    #[test]
    fn starts_the_program_with_run_and_the_job_id() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-cli");
        let out = dir.path().join("args.txt");
        fs::write(
            &script,
            format!("#!/bin/sh\necho \"$@\" > '{}'\n", out.display()),
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

        crate::testutil::retry_while_text_file_busy(|| spawn_run(&script, "data")).unwrap();

        // The program runs in the background: wait for its output.
        for _ in 0..100 {
            if out.exists() && fs::metadata(&out).unwrap().len() > 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(fs::read_to_string(&out).unwrap().trim(), "run data");
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let err = spawn_run(Path::new("/nonexistent/cloudsave-cli"), "data").unwrap_err();
        assert!(matches!(err, Error::Launch { .. }));
    }

    #[test]
    fn only_the_local_sign_in_address_may_be_opened() {
        assert!(is_local_url("http://127.0.0.1:53682/auth?state=abc"));
        assert!(is_local_url("http://localhost:53682/auth"));
        assert!(!is_local_url("https://example.com/"));
        assert!(!is_local_url("http://127.0.0.1.evil.com/"));
        assert!(!is_local_url("http://127.0.0.1:/x"));
        assert!(!is_local_url("file:///etc/passwd"));
        assert!(!is_local_url("http://127.0.0.1:1/a b"));
        assert!(open_local_url("https://example.com/").is_err());
    }
}
