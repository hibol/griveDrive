//! Test against the REAL systemd user session.
//!
//! It is ignored by default because it briefly creates a timer in
//! `~/.config/systemd/user` (named `cloudsave-selftest-<pid>`, removed at the
//! end, even when an assertion fails). Run it on purpose with:
//!
//! ```text
//! cargo test -p cloudsave-core --test systemd_real -- --ignored --nocapture
//! ```
//!
//! What fake `systemctl` calls cannot prove, this does: systemd accepts our
//! units, reads an awkward program path correctly, takes a new schedule into
//! account, and leaves nothing behind.

#![allow(clippy::unwrap_used)] // a panic is how a test reports failure

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;

use chrono::{DateTime, Timelike};
use cloudsave_core::jobs::{Exclude, Job, Mode, Profile, Schedule};
use cloudsave_core::paths::AppPaths;
use cloudsave_core::scheduler::{Scheduler, SystemdScheduler, UserSystemctl};

/// Removes the timer when the test ends, whatever happens.
struct Cleanup<'a> {
    scheduler: &'a SystemdScheduler,
    job_id: String,
}

impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        let _ = self.scheduler.remove(&self.job_id);
    }
}

fn job(id: &str, time: &str) -> Job {
    Job {
        id: id.into(),
        name: id.into(),
        source: PathBuf::from("/tmp"),
        remote: "fake".into(),
        destination: "x".into(),
        mode: Mode::Copy,
        enabled: true,
        paused: false,
        profile: Profile::Normal,
        max_delete: 100,
        schedule: Schedule {
            time: time.into(),
            // A laptop on battery would skip the service and fail the test.
            ac_power_only: false,
            ..Schedule::default()
        },
        exclude: Exclude::default(),
    }
}

fn hour_of(rfc3339: &str) -> u32 {
    DateTime::parse_from_rfc3339(rfc3339).unwrap().hour()
}

#[test]
#[ignore = "touches the real systemd user session; run with --ignored"]
fn real_systemd_install_run_reschedule_and_remove() {
    let paths = AppPaths::from_env().unwrap();
    let id = format!("selftest-{}", std::process::id());

    // A fake CLI in a folder whose name is hostile to a naive ExecStart line:
    // spaces, a '%' specifier and a '$' variable (quotes and backslashes are
    // refused by systemd itself: see `render_service`).
    let dir = tempfile::Builder::new()
        .prefix("dir with space %h $HOME ")
        .tempdir()
        .unwrap();
    let fake_cli = dir.path().join("fake-cli");
    let out = dir.path().join("out.txt");
    fs::write(
        &fake_cli,
        "#!/bin/sh\necho \"$@\" > \"$(dirname \"$0\")/out.txt\"\n",
    )
    .unwrap();
    fs::set_permissions(&fake_cli, fs::Permissions::from_mode(0o755)).unwrap();

    let scheduler = SystemdScheduler::with_systemctl(
        paths.systemd_user_dir(),
        fake_cli,
        Box::new(UserSystemctl),
    );
    let _cleanup = Cleanup {
        scheduler: &scheduler,
        job_id: id.clone(),
    };

    // 1. Install: systemd must load, enable and arm the timer.
    scheduler.apply(&job(&id, "03:00")).unwrap();
    let info = scheduler.timer_info(&id).unwrap();
    assert!(info.installed && info.active, "{info:?}");
    let next = info.next_run.expect("an armed timer has a next run");
    println!("installed, next run: {next}");
    // 03:00 plus a random delay of up to one hour.
    assert!((3..=4).contains(&hour_of(&next)), "{next}");
    assert!(scheduler.installed_job_ids().unwrap().contains(&id));

    // 2. The service really starts the program, with the right arguments.
    let started = Command::new("systemctl")
        .args(["--user", "start", &format!("cloudsave-{id}.service")])
        .output()
        .unwrap();
    assert!(
        started.status.success(),
        "service failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert_eq!(
        fs::read_to_string(&out).unwrap().trim(),
        format!("run {id}")
    );

    // 3. A new schedule is taken into account (needs the restart).
    scheduler.apply(&job(&id, "15:00")).unwrap();
    let next = scheduler.timer_info(&id).unwrap().next_run.unwrap();
    println!("rescheduled, next run: {next}");
    assert!((15..=16).contains(&hour_of(&next)), "{next}");

    // 4. Removal leaves nothing behind.
    scheduler.remove(&id).unwrap();
    let info = scheduler.timer_info(&id).unwrap();
    assert!(!info.installed && !info.active, "{info:?}");
    assert!(!paths
        .systemd_user_dir()
        .join(format!("cloudsave-{id}.timer"))
        .exists());
    assert!(!paths
        .systemd_user_dir()
        .join(format!("cloudsave-{id}.service"))
        .exists());
    assert!(!scheduler.installed_job_ids().unwrap().contains(&id));
}
