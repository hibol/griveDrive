//! Tests of the `cloudsave-cli` program itself: arguments, exit codes, output.
//!
//! They start the real binary with `XDG_*` variables pointing to a temporary
//! folder, and use rclone's `local` backend as a fake Drive. They need the
//! `rclone` command and pass quietly without it.

#![allow(clippy::unwrap_used)] // a panic is how a test reports failure

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Sandbox {
    root: tempfile::TempDir,
}

impl Sandbox {
    /// `None` when rclone is missing.
    fn new() -> Option<Sandbox> {
        if Command::new("rclone").arg("version").output().is_err() {
            eprintln!("rclone not installed: skipping");
            return None;
        }
        let root = tempfile::tempdir().unwrap();
        for dir in ["config/cloudsave", "state", "src", "dst"] {
            fs::create_dir_all(root.path().join(dir)).unwrap();
        }
        fs::write(
            root.path().join("config/cloudsave/rclone.conf"),
            "[fake]\ntype = local\n",
        )
        .unwrap();
        Some(Sandbox { root })
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.root.path().join(relative)
    }

    fn write_config(&self) {
        let config = format!(
            "[[jobs]]\nid = \"demo\"\nname = \"Demo\"\nsource = {:?}\nremote = \"fake\"\ndestination = {:?}\n",
            self.path("src").to_string_lossy(),
            self.path("dst").to_string_lossy()
        );
        fs::write(self.path("config/cloudsave/config.toml"), config).unwrap();
    }

    fn cli(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// Same, on a machine where `systemctl` does not exist: the `PATH` points
    /// to an empty folder. (rclone is not needed by the commands tested this way.)
    fn cli_without_systemd(&self, args: &[&str]) -> Output {
        std::fs::create_dir_all(self.path("empty-bin")).unwrap();
        self.command(args)
            .env("PATH", self.path("empty-bin"))
            .output()
            .unwrap()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cloudsave-cli"));
        command
            .args(args)
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env("XDG_STATE_HOME", self.path("state"));
        command
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn remote_files(sandbox: &Sandbox) -> usize {
    fs::read_dir(sandbox.path("dst")).unwrap().count()
}

#[test]
fn version_prints_the_version() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    let output = sandbox.cli(&["version"]);
    assert!(output.status.success());
    assert!(stdout(&output).starts_with("cloudsave-cli "));
}

#[test]
fn a_missing_configuration_is_reported_clearly() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    let output = sandbox.cli(&["run", "demo"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("configuration"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn an_unknown_job_lists_the_known_ones() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    sandbox.write_config();
    let output = sandbox.cli(&["run", "nope"]);
    assert_eq!(output.status.code(), Some(2));
    let message = stderr(&output);
    assert!(
        message.contains("no job 'nope'") && message.contains("demo"),
        "{message}"
    );
}

#[test]
fn run_copies_the_files_and_status_reports_ok() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    sandbox.write_config();
    fs::write(sandbox.path("src/a.txt"), "hello").unwrap();

    let output = sandbox.cli(&["run", "demo"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).contains("finished: ok"));
    assert_eq!(
        fs::read_to_string(sandbox.path("dst/a.txt")).unwrap(),
        "hello"
    );

    let status = sandbox.cli(&["status", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(json["jobs"]["demo"]["state"], "ok");
    assert_eq!(json["jobs"]["demo"]["last_result"]["transferred_files"], 1);

    let text = sandbox.cli(&["status", "demo"]);
    assert!(stdout(&text).starts_with("demo: ok"));
}

#[test]
fn an_empty_source_fails_with_code_1_and_leaves_the_remote_alone() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    sandbox.write_config();
    fs::write(sandbox.path("dst/precious.txt"), "keep").unwrap();

    let output = sandbox.cli(&["run", "demo"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("empty"), "{}", stderr(&output));
    assert!(sandbox.path("dst/precious.txt").exists());

    let status = sandbox.cli(&["status", "--json"]);
    let json: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(json["jobs"]["demo"]["state"], "error");
    assert_eq!(
        json["jobs"]["demo"]["last_error"]["kind"],
        "source_unavailable"
    );
}

#[test]
fn dry_run_lists_what_would_be_copied_and_changes_nothing() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    sandbox.write_config();
    fs::write(sandbox.path("src/a.txt"), "hello").unwrap();

    let output = sandbox.cli(&["dry-run", "demo"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("would copy 1 files"), "{text}");
    assert!(text.contains("a.txt"), "{text}");
    assert_eq!(remote_files(&sandbox), 0);
    assert!(!sandbox.path("state/cloudsave/status.json").exists());
}

#[test]
fn status_without_any_run_says_so() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    let output = sandbox.cli(&["status"]);
    assert!(output.status.success());
    assert!(stdout(&output).contains("no job has run yet"));
}

#[test]
fn without_systemd_the_schedule_command_says_so_and_writes_nothing() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    sandbox.write_config();
    let output = sandbox.cli_without_systemd(&["schedule", "apply"]);
    assert_eq!(output.status.code(), Some(2));
    let message = stderr(&output);
    assert!(message.contains("systemd is not available"), "{message}");
    assert!(
        !sandbox.path("config/systemd").exists(),
        "no unit may be written when systemd cannot be used"
    );
}

#[test]
fn status_still_works_without_systemd_and_leaves_next_run_empty() {
    let Some(sandbox) = Sandbox::new() else {
        return;
    };
    sandbox.write_config();
    fs::write(sandbox.path("src/a.txt"), "x").unwrap();
    assert!(sandbox.cli(&["run", "demo"]).status.success());

    let output = sandbox.cli_without_systemd(&["status", "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["jobs"]["demo"]["state"], "ok");
    assert!(json["jobs"]["demo"]["next_run"].is_null());
}
