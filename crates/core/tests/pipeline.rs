//! End-to-end tests of the backup pipeline.
//!
//! rclone's `local` backend plays the part of Google Drive: the "remote" is a
//! plain temporary folder. This exercises the real rclone with our generated
//! filters, flags and safety checks, without any Google account
//! (CLAUDE.md, "Tests"). The tests need the `rclone` command; without it they
//! print a notice and pass.

#![allow(clippy::unwrap_used)] // a panic is how a test reports failure

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use cloudsave_core::jobs::{Exclude, Job, Mode, Profile, Schedule};
use cloudsave_core::lock::JobLock;
use cloudsave_core::network::{MeteredCheck, NetworkCheck};
use cloudsave_core::paths::AppPaths;
use cloudsave_core::rclone::{PathLocator, RunKind};
use cloudsave_core::runner::{run_job, NotRunReason, RunContext, RunResult};
use cloudsave_core::status::{ErrorKind, RunState, StatusStore};

struct FakeNetwork(bool);
impl NetworkCheck for FakeNetwork {
    fn is_online(&self) -> bool {
        self.0
    }
}

struct FakeMetered(bool);
impl MeteredCheck for FakeMetered {
    fn is_metered(&self) -> bool {
        self.0
    }
}

/// A sandbox: source folder, "remote" folder, and our config/state folders.
struct Env {
    _dir: tempfile::TempDir,
    paths: AppPaths,
    src: PathBuf,
    dst: PathBuf,
    /// What the fake "metered connection" check answers.
    metered: bool,
}

/// `None` when rclone is not installed (the test then does nothing).
fn env() -> Option<Env> {
    if std::process::Command::new("rclone")
        .arg("version")
        .output()
        .is_err()
    {
        eprintln!("rclone not installed: skipping");
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let paths = AppPaths::with_roots(&root.join("config"), &root.join("state"));
    let src = root.join("src");
    let dst = root.join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    // A dedicated rclone.conf with a "local" remote named `fake`.
    fs::create_dir_all(paths.config_dir()).unwrap();
    // `fakedrive` is never contacted: it only exists so that a job can point at
    // a remote that needs the network.
    fs::write(
        paths.rclone_conf(),
        "[fake]\ntype = local\n\n[fakedrive]\ntype = drive\n",
    )
    .unwrap();
    Some(Env {
        _dir: dir,
        paths,
        src,
        dst,
        metered: false,
    })
}

impl Env {
    fn job(&self, mode: Mode) -> Job {
        Job {
            id: "test".into(),
            name: "Test".into(),
            source: self.src.clone(),
            remote: "fake".into(),
            destination: self.dst.to_string_lossy().into_owned(),
            mode,
            enabled: true,
            paused: false,
            profile: Profile::Normal,
            max_delete: 100,
            schedule: Schedule::default(),
            exclude: Exclude {
                global_patterns: Vec::new(),
                ..Exclude::default()
            },
        }
    }

    fn run(&self, job: &Job, kind: RunKind) -> RunResult {
        self.run_with_network(job, kind, true)
    }

    /// Like `run`, but tolerates the lock still looking taken just after the
    /// previous run of the same test: a `flock` is shared with any child
    /// process forked by *another test thread* until that child calls `exec`
    /// (see the comment in `src/lock.rs`). The real CLI is single-threaded and
    /// never sees this.
    fn run_with_network(&self, job: &Job, kind: RunKind, online: bool) -> RunResult {
        for _ in 0..100 {
            let result = self.run_once(job, kind, online);
            if !matches!(result, RunResult::AlreadyRunning) {
                return result;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("the job stayed locked for 2 seconds");
    }

    /// One attempt, no waiting.
    fn run_once(&self, job: &Job, kind: RunKind, online: bool) -> RunResult {
        let locator = PathLocator::from_env(None);
        let network = FakeNetwork(online);
        let ctx = RunContext {
            paths: &self.paths,
            locator: &locator,
            network: &network,
            metered: &FakeMetered(self.metered),
        };
        run_job(&ctx, job, kind).unwrap()
    }

    fn state(&self) -> RunState {
        StatusStore::new(&self.paths).read().jobs["test"].state
    }
}

/// Relative paths of all files under `root`.
fn files_in(root: &Path) -> BTreeSet<String> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeSet<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let relative = path.strip_prefix(base).unwrap();
                out.insert(relative.to_string_lossy().into_owned());
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(root, root, &mut out);
    out
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn finished_state(result: &RunResult) -> RunState {
    match result {
        RunResult::Finished { outcome, .. } => outcome.state,
        other => panic!("expected a finished run, got {other:?}"),
    }
}

// ---------------------------------------------------------------- copy mode

#[test]
fn copy_saves_files_and_a_new_folder_is_saved_by_default() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "a");
    write(&env.src.join("docs/b.txt"), "b");
    let job = env.job(Mode::Copy);

    assert_eq!(finished_state(&env.run(&job, RunKind::Real)), RunState::Ok);
    assert_eq!(files_in(&env.dst), files_in(&env.src));
    assert_eq!(env.state(), RunState::Ok);

    // Acceptance criterion 4: a folder created later is saved with no setting.
    write(&env.src.join("brand new/c.txt"), "c");
    assert_eq!(finished_state(&env.run(&job, RunKind::Real)), RunState::Ok);
    assert!(files_in(&env.dst).contains("brand new/c.txt"));

    let status = StatusStore::new(&env.paths).read();
    let last = status.jobs["test"].last_result.as_ref().unwrap();
    assert_eq!(last.state, RunState::Ok);
    assert!(status.jobs["test"].progress.is_none());
    assert!(env.paths.log_file("test", &chrono_today()).exists());
}

fn chrono_today() -> String {
    // The run log is named after the local date.
    std::process::Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap()
}

#[test]
fn copy_never_deletes_anything_on_the_remote() {
    let Some(env) = env() else { return };
    write(&env.src.join("kept.txt"), "x");
    write(&env.dst.join("only-on-remote.txt"), "precious");
    let job = env.job(Mode::Copy);
    assert_eq!(finished_state(&env.run(&job, RunKind::Real)), RunState::Ok);
    assert!(files_in(&env.dst).contains("only-on-remote.txt"));
}

#[test]
fn source_and_names_with_spaces_and_shell_characters_are_fine() {
    let Some(env) = env() else { return };
    let odd = env
        .src
        .parent()
        .unwrap()
        .join("my src; touch pwned $(id) `x`");
    write(&odd.join("f ; echo hi.txt"), "x");
    let mut job = env.job(Mode::Copy);
    job.source = odd;
    assert_eq!(finished_state(&env.run(&job, RunKind::Real)), RunState::Ok);
    assert!(files_in(&env.dst).contains("f ; echo hi.txt"));
    assert!(!env.src.parent().unwrap().join("pwned").exists());
}

// --------------------------------------------------------------- exclusions

/// Folder names that are special for rclone's glob syntax (docs/spikes.md §3.5).
const TRICKY_NAMES: [&str; 8] = [
    "my dir",
    "été à Noël",
    "a[1]",
    "star*",
    "q?",
    "br{a,b}",
    "back\\slash",
    "[x]",
];

#[test]
fn excluded_folders_are_never_sent_even_with_special_characters() {
    let Some(env) = env() else { return };
    for name in TRICKY_NAMES {
        write(&env.src.join(name).join("secret.txt"), "no");
        // Same name deeper down: the exclusion is anchored, so it is kept.
        write(&env.src.join("sub").join(name).join("kept.txt"), "yes");
    }
    // Names that a badly escaped glob would also swallow.
    write(&env.src.join("starfish/kept.txt"), "yes");
    write(&env.src.join("qa/kept.txt"), "yes");
    write(&env.src.join("plain/kept.txt"), "yes");

    let mut job = env.job(Mode::Copy);
    job.exclude.paths = TRICKY_NAMES.iter().map(|n| format!("/{n}")).collect();
    assert_eq!(finished_state(&env.run(&job, RunKind::Real)), RunState::Ok);

    let sent = files_in(&env.dst);
    for name in TRICKY_NAMES {
        assert!(
            !sent.contains(&format!("{name}/secret.txt")),
            "{name:?} must be excluded"
        );
        assert!(
            sent.contains(&format!("sub/{name}/kept.txt")),
            "sub/{name:?} must be kept"
        );
    }
    for kept in ["starfish/kept.txt", "qa/kept.txt", "plain/kept.txt"] {
        assert!(sent.contains(kept), "{kept} must not be over-filtered");
    }
}

#[test]
fn nested_excluded_paths_and_leading_trailing_slashes_work() {
    let Some(env) = env() else { return };
    write(&env.src.join("Videos/brut/clip.mp4"), "x");
    write(&env.src.join("Videos/final/clip.mp4"), "x");
    write(&env.src.join("Telechargements/f.iso"), "x");
    let mut job = env.job(Mode::Copy);
    job.exclude.paths = vec!["/Videos/brut".into(), "Telechargements/".into()];
    env.run(&job, RunKind::Real);
    let sent = files_in(&env.dst);
    assert!(sent.contains("Videos/final/clip.mp4"));
    assert!(!sent.contains("Videos/brut/clip.mp4"));
    assert!(!sent.contains("Telechargements/f.iso"));
}

#[test]
fn global_patterns_apply_at_any_depth() {
    let Some(env) = env() else { return };
    write(&env.src.join("node_modules/lib/index.js"), "x");
    write(&env.src.join("app/node_modules/lib/index.js"), "x");
    write(&env.src.join("app/main.js"), "x");
    write(&env.src.join("notes.tmp"), "x");
    write(&env.src.join("deep/er/cache.tmp"), "x");
    let mut job = env.job(Mode::Copy);
    job.exclude.global_patterns = vec!["node_modules".into(), "*.tmp".into()];
    env.run(&job, RunKind::Real);
    assert_eq!(
        files_in(&env.dst),
        BTreeSet::from(["app/main.js".to_string()])
    );
}

#[test]
fn a_nobackup_marker_and_cachedir_tag_exclude_their_folder() {
    let Some(env) = env() else { return };
    write(&env.src.join("private/.nobackup"), "");
    write(&env.src.join("private/diary.txt"), "x");
    write(
        &env.src.join("browser/CACHEDIR.TAG"),
        "Signature: 8a477f597d28d172789f06886806bc55",
    );
    write(&env.src.join("browser/cache.bin"), "x");
    write(&env.src.join("public/readme.txt"), "x");
    let job = env.job(Mode::Copy);
    env.run(&job, RunKind::Real);
    assert_eq!(
        files_in(&env.dst),
        BTreeSet::from(["public/readme.txt".to_string()])
    );
}

#[test]
fn symlinks_are_not_followed() {
    let Some(env) = env() else { return };
    write(&env.src.join("real.txt"), "x");
    std::os::unix::fs::symlink("real.txt", env.src.join("link")).unwrap();
    let job = env.job(Mode::Copy);
    assert_eq!(finished_state(&env.run(&job, RunKind::Real)), RunState::Ok);
    assert_eq!(files_in(&env.dst), BTreeSet::from(["real.txt".to_string()]));
}

// ------------------------------------------------------------ sync and safety

#[test]
fn sync_mirrors_the_source_and_deletes_extra_files() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "a");
    write(&env.dst.join("stale.txt"), "old");
    let job = env.job(Mode::Sync);
    assert_eq!(finished_state(&env.run(&job, RunKind::Real)), RunState::Ok);
    assert_eq!(files_in(&env.dst), BTreeSet::from(["a.txt".to_string()]));
}

#[test]
fn an_empty_or_missing_source_deletes_nothing_in_either_mode() {
    let Some(env) = env() else { return };
    write(&env.dst.join("precious.txt"), "do not lose me");
    for mode in [Mode::Copy, Mode::Sync] {
        let job = env.job(mode);

        // Empty folder: an unmounted disk looks like this.
        let result = env.run(&job, RunKind::Real);
        let RunResult::Failed(info) = &result else {
            panic!("expected a refusal, got {result:?}");
        };
        assert_eq!(info.kind, ErrorKind::SourceUnavailable);
        assert_eq!(result.exit_code(), 1);
        assert_eq!(env.state(), RunState::Error);
        assert!(files_in(&env.dst).contains("precious.txt"), "{mode:?}");

        // Missing folder.
        let mut missing = job.clone();
        missing.source = env.src.join("not-mounted");
        assert!(matches!(
            env.run(&missing, RunKind::Real),
            RunResult::Failed(_)
        ));
        assert!(files_in(&env.dst).contains("precious.txt"), "{mode:?}");
    }
}

#[test]
fn max_delete_limits_the_damage_but_does_not_prevent_it() {
    // Documents docs/spikes.md §3.4: rclone deletes N files, then stops.
    let Some(env) = env() else { return };
    write(&env.src.join("keep.txt"), "x");
    for i in 0..20 {
        write(&env.dst.join(format!("old{i}.txt")), "x");
    }
    let mut job = env.job(Mode::Sync);
    job.max_delete = 3;
    let result = env.run(&job, RunKind::Real);
    let RunResult::Finished { outcome, .. } = &result else {
        panic!("{result:?}");
    };
    assert_eq!(outcome.state, RunState::Error);
    assert_eq!(outcome.error.as_ref().unwrap().kind, ErrorKind::MaxDelete);
    assert_eq!(env.state(), RunState::Error);
    // 21 files before; at most 3 were deleted.
    assert!(files_in(&env.dst).len() >= 18);
}

// ------------------------------------------------------------------- errors

#[test]
fn an_unreadable_file_gives_a_warning_and_the_rest_is_saved() {
    let Some(env) = env() else { return };
    write(&env.src.join("ok.txt"), "x");
    let locked = env.src.join("locked.txt");
    write(&locked, "x");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::File::open(&locked).is_ok() {
        eprintln!("running as root: permissions are not enforced, skipping");
        return;
    }
    let result = env.run(&env.job(Mode::Copy), RunKind::Real);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();

    let RunResult::Finished { outcome, summary } = &result else {
        panic!("{result:?}");
    };
    assert_eq!(outcome.state, RunState::Warning);
    assert_eq!(result.exit_code(), 0, "a warning is not a failed service");
    assert_eq!(summary.file_errors[0].object, "locked.txt");
    assert!(files_in(&env.dst).contains("ok.txt"));
    assert_eq!(env.state(), RunState::Warning);
}

#[test]
fn an_unknown_remote_is_an_error() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "x");
    let mut job = env.job(Mode::Copy);
    job.remote = "nope".into();
    let result = env.run(&job, RunKind::Real);
    let RunResult::Finished { outcome, .. } = &result else {
        panic!("{result:?}");
    };
    assert_eq!(outcome.state, RunState::Error);
    assert_eq!(
        outcome.error.as_ref().unwrap().kind,
        ErrorKind::RemoteConfig
    );
    assert_eq!(env.state(), RunState::Error);
}

#[test]
fn a_missing_rclone_stops_the_job_with_instructions() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "x");
    let locator = PathLocator {
        path_var: Some("/nonexistent".into()),
        configured: None,
    };
    let network = FakeNetwork(true);
    let ctx = RunContext {
        paths: &env.paths,
        locator: &locator,
        network: &network,
        metered: &FakeMetered(false),
    };
    let result = run_job(&ctx, &env.job(Mode::Copy), RunKind::Real).unwrap();
    let RunResult::Failed(info) = result else {
        panic!("expected a failure");
    };
    assert_eq!(info.kind, ErrorKind::RcloneUnavailable);
    assert!(info.message.contains("rclone.org"));
    assert!(files_in(&env.dst).is_empty());
}

// ------------------------------------------------------- run control and state

#[test]
fn no_network_is_offline_not_an_error() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "x");
    let mut job = env.job(Mode::Copy);
    job.remote = "fakedrive".into();
    let result = env.run_with_network(&job, RunKind::Real, false);
    assert!(matches!(result, RunResult::NotRun(NotRunReason::Offline)));
    assert_eq!(result.exit_code(), 0);
    assert_eq!(env.state(), RunState::Offline);
    assert!(files_in(&env.dst).is_empty());
}

#[test]
fn skip_on_metered_skips_scheduled_runs_but_not_previews() {
    let Some(mut env) = env() else { return };
    write(&env.src.join("a.txt"), "x");
    env.metered = true;

    let mut job = env.job(Mode::Copy);
    job.schedule.skip_on_metered = true;
    let result = env.run(&job, RunKind::Real);
    assert!(
        matches!(result, RunResult::NotRun(NotRunReason::Metered)),
        "{result:?}"
    );
    assert_eq!(result.exit_code(), 0);
    assert!(files_in(&env.dst).is_empty());
    assert!(
        !env.paths.status_file().exists(),
        "a skipped run leaves no trace"
    );

    // A manual preview is not a scheduled backup: it goes ahead.
    assert!(matches!(
        env.run(&job, RunKind::DryRun),
        RunResult::Finished { .. }
    ));

    // The setting is off by default: a metered connection does not block.
    let default_job = env.job(Mode::Copy);
    assert_eq!(
        finished_state(&env.run(&default_job, RunKind::Real)),
        RunState::Ok
    );
}

#[test]
fn a_local_remote_does_not_need_the_network() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "x");
    let result = env.run_with_network(&env.job(Mode::Copy), RunKind::Real, false);
    assert_eq!(finished_state(&result), RunState::Ok);
}

#[test]
fn paused_and_disabled_jobs_do_not_run() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "x");

    let mut paused = env.job(Mode::Copy);
    paused.paused = true;
    let result = env.run(&paused, RunKind::Real);
    assert!(
        matches!(result, RunResult::NotRun(NotRunReason::Paused)),
        "{result:?}"
    );
    assert_eq!(env.state(), RunState::Paused);

    let mut disabled = env.job(Mode::Copy);
    disabled.enabled = false;
    let result = env.run(&disabled, RunKind::Real);
    assert!(
        matches!(result, RunResult::NotRun(NotRunReason::Disabled)),
        "{result:?}"
    );
    assert!(files_in(&env.dst).is_empty());
}

#[test]
fn a_second_run_of_the_same_job_leaves_quietly() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "x");
    let _held = JobLock::try_acquire(&env.paths, "test").unwrap().unwrap();
    let result = env.run_once(&env.job(Mode::Copy), RunKind::Real, true);
    assert!(matches!(result, RunResult::AlreadyRunning));
    assert_eq!(result.exit_code(), 0);
    assert!(files_in(&env.dst).is_empty());
}

// ------------------------------------------------------------------ dry run

#[test]
fn dry_run_changes_nothing_and_reports_what_would_happen() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "12345");
    write(&env.src.join("sub/b.txt"), "123");
    write(&env.dst.join("stale.txt"), "old");
    let mut job = env.job(Mode::Sync);
    // A dry run previews a job that is not activated yet.
    job.enabled = false;

    let result = env.run(&job, RunKind::DryRun);
    let RunResult::Finished { summary, outcome } = &result else {
        panic!("{result:?}");
    };
    assert_eq!(outcome.state, RunState::Ok);
    assert_eq!(summary.would_copy_files, 2);
    assert_eq!(summary.would_copy_bytes, 8);
    assert_eq!(summary.would_delete_files, 1);

    assert_eq!(
        files_in(&env.dst),
        BTreeSet::from(["stale.txt".to_string()])
    );
    assert!(
        !env.paths.status_file().exists(),
        "a preview must not write status.json"
    );
}

#[test]
fn dry_run_also_refuses_an_empty_source() {
    let Some(env) = env() else { return };
    let result = env.run(&env.job(Mode::Sync), RunKind::DryRun);
    assert!(matches!(result, RunResult::Failed(_)));
}

// ------------------------------------------------------------------ secrets

#[test]
fn the_generated_files_are_private_and_contain_no_secret() {
    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "x");
    env.run(&env.job(Mode::Copy), RunKind::Real);
    let filter = env.paths.filter_file("test");
    let mode = fs::metadata(&filter).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    let log = fs::read_to_string(env.paths.log_file("test", &chrono_today())).unwrap();
    assert!(
        log.contains("--config"),
        "the command is recorded for the journal"
    );
    assert!(!log.to_lowercase().contains("token"));
}

// ------------------------------------------------------- unusual folder names

#[test]
fn folder_names_with_edge_spaces_and_dots_can_be_excluded() {
    let Some(env) = env() else { return };
    let names = [
        "trailing ",
        " leading",
        ".hidden",
        "#hash",
        "; semi",
        "-dash",
    ];
    for name in names {
        write(&env.src.join(name).join("secret.txt"), "no");
    }
    write(&env.src.join("trailing/kept.txt"), "yes"); // no trailing space
    let mut job = env.job(Mode::Copy);
    job.exclude.paths = names.iter().map(|n| format!("/{n}")).collect();
    env.run(&job, RunKind::Real);
    assert_eq!(
        files_in(&env.dst),
        BTreeSet::from(["trailing/kept.txt".to_string()])
    );
}

// ------------------------------------------------------------------- stopping

#[test]
fn stop_ends_a_running_backup_and_records_it_as_interrupted() {
    use cloudsave_core::stop::{stop_job, StopResult};

    let Some(env) = env() else { return };
    write(&env.src.join("a.txt"), "x");
    // A fake rclone that answers the two quick questions and then "works" for
    // 30 seconds, like a long upload. `exec` makes `sleep` take its place, so
    // the process number written by the runner is the one to signal.
    let bin = tempfile::tempdir().unwrap();
    let script = bin.path().join("rclone");
    fs::write(
        &script,
        "#!/bin/sh\ncase \"$1\" in\n  version) echo 'rclone v1.60.1' ;;\n  listremotes) echo 'fake: local' ;;\n  *) exec sleep 30 ;;\nesac\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let path_var = bin.path().to_string_lossy().into_owned();
    let job = env.job(Mode::Copy);
    let paths = env.paths.clone();

    let started = std::time::Instant::now();
    std::thread::scope(|scope| {
        // The run context is built inside the thread: it holds references to
        // objects that are not meant to be shared between threads.
        let run = scope.spawn(|| {
            let locator = PathLocator {
                path_var: Some(path_var.clone()),
                configured: None,
            };
            let network = FakeNetwork(true);
            let metered = FakeMetered(false);
            let ctx = RunContext {
                paths: &paths,
                locator: &locator,
                network: &network,
                metered: &metered,
            };
            run_job(&ctx, &job, RunKind::Real).unwrap()
        });
        // `stop_job` waits for the run to have started rclone.
        let mut stopped = None;
        for _ in 0..100 {
            match stop_job(&env.paths, "test").unwrap() {
                StopResult::Requested => {
                    stopped = Some(StopResult::Requested);
                    break;
                }
                // The thread may not have taken the lock yet.
                StopResult::NotRunning => std::thread::sleep(std::time::Duration::from_millis(50)),
            }
        }
        assert_eq!(stopped, Some(StopResult::Requested));
        let result = run.join().unwrap();
        assert_eq!(finished_state(&result), RunState::Interrupted);
    });
    assert!(
        started.elapsed().as_secs() < 20,
        "the fake sleep was not cut"
    );
    assert_eq!(env.state(), RunState::Interrupted);
    // Nothing is running any more.
    assert_eq!(
        stop_job(&env.paths, "test").unwrap(),
        StopResult::NotRunning
    );
}
