//! Building the rclone command line (SPEC.md §4.6).
//!
//! The result is a list of separate arguments handed to `Command::args`: no
//! shell is involved and nothing is glued into a command string (CLAUDE.md,
//! principle 2). A folder called `a; rm -rf ~` is therefore just a folder name.

use std::ffi::OsString;

use crate::jobs::{Job, Mode, Profile};
use crate::paths::AppPaths;

/// Real run, or a preview that changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunKind {
    Real,
    DryRun,
}

/// The four numbers that differ between speed profiles.
#[derive(Debug, PartialEq, Eq)]
struct ProfileSettings {
    transfers: u32,
    checkers: u32,
    tpslimit: u32,
    pacer_min_sleep_ms: u32,
}

fn profile_settings(profile: Profile) -> ProfileSettings {
    match profile {
        Profile::Cautious => ProfileSettings {
            transfers: 2,
            checkers: 4,
            tpslimit: 5,
            pacer_min_sleep_ms: 200,
        },
        Profile::Normal => ProfileSettings {
            transfers: 4,
            checkers: 4,
            tpslimit: 8,
            pacer_min_sleep_ms: 150,
        },
        Profile::Fast => ProfileSettings {
            transfers: 8,
            checkers: 8,
            tpslimit: 10,
            pacer_min_sleep_ms: 100,
        },
    }
}

/// Append `--name value` (two separate arguments).
fn add_option(args: &mut Vec<OsString>, name: &str, value: &str) {
    args.push(OsString::from(name));
    args.push(OsString::from(value));
}

/// Append a flag that takes no value, such as `--dry-run`.
fn add_switch(args: &mut Vec<OsString>, name: &str) {
    args.push(OsString::from(name));
}

/// Arguments of `rclone copy|sync ...` for a job.
///
/// There is deliberately no `--log-file`: we read rclone's JSON log on stderr
/// ourselves, which gives live progress and keeps non-JSON lines in order.
pub fn build_args(job: &Job, paths: &AppPaths, kind: RunKind) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();

    args.push(OsString::from(match job.mode {
        Mode::Copy => "copy",
        Mode::Sync => "sync",
    }));

    // Source and destination. The source is passed as an OsString, so even a
    // name that is not valid UTF-8 survives.
    args.push(job.source.as_os_str().to_owned());
    args.push(OsString::from(format!(
        "{}:{}",
        job.remote, job.destination
    )));

    // Our own rclone.conf, never the user's (CLAUDE.md, principle 5).
    args.push(OsString::from("--config"));
    args.push(paths.rclone_conf().into_os_string());
    args.push(OsString::from("--filter-from"));
    args.push(paths.filter_file(&job.id).into_os_string());

    if !job.exclude.marker_file.is_empty() {
        add_option(&mut args, "--exclude-if-present", &job.exclude.marker_file);
    }
    if job.exclude.exclude_caches {
        // rclone has no --exclude-caches flag (docs/spikes.md §4.2).
        add_option(&mut args, "--exclude-if-present", "CACHEDIR.TAG");
    }

    let speed = profile_settings(job.profile);
    add_option(&mut args, "--transfers", &speed.transfers.to_string());
    add_option(&mut args, "--checkers", &speed.checkers.to_string());
    add_option(&mut args, "--tpslimit", &speed.tpslimit.to_string());
    add_option(
        &mut args,
        "--drive-pacer-min-sleep",
        &format!("{}ms", speed.pacer_min_sleep_ms),
    );
    add_option(&mut args, "--drive-chunk-size", "32M");
    add_switch(&mut args, "--drive-stop-on-upload-limit");
    add_option(&mut args, "--retries", "5");
    add_option(&mut args, "--low-level-retries", "20");

    add_switch(&mut args, "--use-json-log");
    add_option(&mut args, "--stats", "5s");
    add_option(&mut args, "--log-level", "INFO");

    if job.mode == Mode::Sync {
        // A damage limit, not a guarantee: see docs/spikes.md §3.4.
        add_option(&mut args, "--max-delete", &job.max_delete.to_string());
    }
    if kind == RunKind::DryRun {
        add_switch(&mut args, "--dry-run");
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::{Exclude, Schedule};
    use std::path::{Path, PathBuf};

    fn job(mode: Mode, profile: Profile) -> Job {
        Job {
            id: "data".into(),
            name: "Data".into(),
            source: PathBuf::from("/mnt/data"),
            remote: "gdrive".into(),
            destination: "MyLaptop/Data".into(),
            mode,
            enabled: true,
            paused: false,
            profile,
            max_delete: 100,
            schedule: Schedule::default(),
            exclude: Exclude::default(),
        }
    }

    fn paths() -> AppPaths {
        AppPaths::with_roots(Path::new("/cfg"), Path::new("/state"))
    }

    fn args_as_strings(job: &Job, kind: RunKind) -> Vec<String> {
        build_args(job, &paths(), kind)
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    /// The value following a flag.
    fn value_of<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
        let at = args.iter().position(|a| a == flag)?;
        args.get(at + 1).map(String::as_str)
    }

    #[test]
    fn copy_command_matches_the_spec_reference() {
        let args = args_as_strings(&job(Mode::Copy, Profile::Normal), RunKind::Real);
        assert_eq!(&args[..3], ["copy", "/mnt/data", "gdrive:MyLaptop/Data"]);
        assert_eq!(
            value_of(&args, "--config"),
            Some("/cfg/cloudsave/rclone.conf")
        );
        assert_eq!(
            value_of(&args, "--filter-from"),
            Some("/state/cloudsave/jobs/data.filter")
        );
        assert_eq!(value_of(&args, "--transfers"), Some("4"));
        assert_eq!(value_of(&args, "--checkers"), Some("4"));
        assert_eq!(value_of(&args, "--tpslimit"), Some("8"));
        assert_eq!(value_of(&args, "--drive-pacer-min-sleep"), Some("150ms"));
        assert_eq!(value_of(&args, "--drive-chunk-size"), Some("32M"));
        assert_eq!(value_of(&args, "--retries"), Some("5"));
        assert_eq!(value_of(&args, "--low-level-retries"), Some("20"));
        assert_eq!(value_of(&args, "--stats"), Some("5s"));
        assert_eq!(value_of(&args, "--log-level"), Some("INFO"));
        assert!(args.contains(&"--use-json-log".to_string()));
        assert!(args.contains(&"--drive-stop-on-upload-limit".to_string()));
    }

    #[test]
    fn use_json_log_is_a_bare_flag() {
        let args = args_as_strings(&job(Mode::Copy, Profile::Normal), RunKind::Real);
        let at = args.iter().position(|a| a == "--use-json-log").unwrap();
        assert_eq!(args[at + 1], "--stats", "no stray value after the flag");
        assert!(!args.iter().any(|a| a.is_empty()), "no empty argument");
    }

    #[test]
    fn both_exclude_if_present_flags_are_given() {
        let args = args_as_strings(&job(Mode::Copy, Profile::Normal), RunKind::Real);
        let markers: Vec<&str> = args
            .windows(2)
            .filter(|w| w[0] == "--exclude-if-present")
            .map(|w| w[1].as_str())
            .collect();
        assert_eq!(markers, vec![".nobackup", "CACHEDIR.TAG"]);
        assert!(!args.iter().any(|a| a == "--exclude-caches"));
    }

    #[test]
    fn marker_and_cache_flags_can_be_disabled() {
        let mut j = job(Mode::Copy, Profile::Normal);
        j.exclude.marker_file = String::new();
        j.exclude.exclude_caches = false;
        let args = args_as_strings(&j, RunKind::Real);
        assert!(!args.iter().any(|a| a == "--exclude-if-present"));
    }

    #[test]
    fn profiles_change_the_throughput_flags() {
        let careful = args_as_strings(&job(Mode::Copy, Profile::Cautious), RunKind::Real);
        assert_eq!(value_of(&careful, "--transfers"), Some("2"));
        assert_eq!(value_of(&careful, "--tpslimit"), Some("5"));
        assert_eq!(value_of(&careful, "--drive-pacer-min-sleep"), Some("200ms"));
        let fast = args_as_strings(&job(Mode::Copy, Profile::Fast), RunKind::Real);
        assert_eq!(value_of(&fast, "--transfers"), Some("8"));
        assert_eq!(value_of(&fast, "--checkers"), Some("8"));
        assert_eq!(value_of(&fast, "--tpslimit"), Some("10"));
        assert_eq!(value_of(&fast, "--drive-pacer-min-sleep"), Some("100ms"));
    }

    #[test]
    fn copy_mode_can_never_delete() {
        let args = args_as_strings(&job(Mode::Copy, Profile::Normal), RunKind::Real);
        assert_eq!(args[0], "copy");
        assert!(!args
            .iter()
            .any(|a| a == "--max-delete" || a.starts_with("--delete")));
    }

    #[test]
    fn sync_mode_always_carries_max_delete() {
        let mut j = job(Mode::Sync, Profile::Normal);
        j.max_delete = 7;
        let args = args_as_strings(&j, RunKind::Real);
        assert_eq!(args[0], "sync");
        assert_eq!(value_of(&args, "--max-delete"), Some("7"));
    }

    #[test]
    fn dry_run_adds_the_flag_only_when_asked() {
        let j = job(Mode::Copy, Profile::Normal);
        assert!(args_as_strings(&j, RunKind::DryRun).contains(&"--dry-run".to_string()));
        assert!(!args_as_strings(&j, RunKind::Real).contains(&"--dry-run".to_string()));
    }

    #[test]
    fn hostile_names_stay_single_arguments() {
        let mut j = job(Mode::Copy, Profile::Normal);
        j.source = PathBuf::from("/mnt/a; rm -rf ~ $(whoami) `x`");
        j.destination = "dir with spaces/é*[1]".into();
        let args = args_as_strings(&j, RunKind::Real);
        assert_eq!(args[1], "/mnt/a; rm -rf ~ $(whoami) `x`");
        assert_eq!(args[2], "gdrive:dir with spaces/é*[1]");
    }

    #[test]
    fn never_logs_to_a_file_or_prints_the_config() {
        let args = args_as_strings(&job(Mode::Copy, Profile::Normal), RunKind::Real);
        assert!(!args.iter().any(|a| a == "--log-file"));
    }
}
