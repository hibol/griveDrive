//! What the desktop app does with the core, checked against rclone's `local`
//! backend (a temporary folder plays Google Drive): folder listing, preview,
//! and the journal of a real run.

#![allow(clippy::unwrap_used)] // a panic is how a test reports failure

use std::fs;
use std::path::PathBuf;

use cloudsave_core::browse::list_remote_dirs;
use cloudsave_core::jobs::{Exclude, Job, Mode, Profile, Schedule};
use cloudsave_core::journal::{list_runs, run_detail};
use cloudsave_core::network::{MeteredCheck, NetworkCheck};
use cloudsave_core::paths::AppPaths;
use cloudsave_core::preview::{run_preview, PreviewStatus};
use cloudsave_core::rclone::{PathLocator, Rclone, RunKind};
use cloudsave_core::runner::{run_job, RunContext, RunResult};
use cloudsave_core::status::{ErrorKind, RunState};

struct Online;
impl NetworkCheck for Online {
    fn is_online(&self) -> bool {
        true
    }
}
impl MeteredCheck for Online {
    fn is_metered(&self) -> bool {
        false
    }
}

struct Env {
    _dir: tempfile::TempDir,
    paths: AppPaths,
    src: PathBuf,
    dst: PathBuf,
    rclone: Rclone,
}

fn env() -> Option<Env> {
    let rclone = Rclone::detect(&PathLocator::from_env(None)).ok();
    let Some(rclone) = rclone else {
        eprintln!("rclone not installed: skipping");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::with_roots(&dir.path().join("config"), &dir.path().join("state"));
    let src = dir.path().join("src");
    let dst = dir.path().join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();
    fs::create_dir_all(paths.config_dir()).unwrap();
    fs::write(paths.rclone_conf(), "[fake]\ntype = local\n").unwrap();
    Some(Env {
        _dir: dir,
        paths,
        src,
        dst,
        rclone,
    })
}

impl Env {
    fn job(&self) -> Job {
        Job {
            id: "test".into(),
            name: "Test".into(),
            source: self.src.clone(),
            remote: "fake".into(),
            destination: self.dst.to_string_lossy().into_owned(),
            mode: Mode::Copy,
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
}

#[test]
fn lists_remote_folders_and_treats_a_missing_one_as_empty() {
    let Some(env) = env() else { return };
    for name in ["Photos", "my docs", "[x] odd*name", "été"] {
        fs::create_dir_all(env.dst.join(name)).unwrap();
    }
    fs::write(env.dst.join("a file"), "x").unwrap();
    let root = env.dst.to_string_lossy().into_owned();

    let names = list_remote_dirs(&env.rclone, &env.paths, "fake", &root).unwrap();
    assert_eq!(names, ["[x] odd*name", "my docs", "Photos", "été"]);

    let missing = format!("{root}/not-created-yet");
    assert!(list_remote_dirs(&env.rclone, &env.paths, "fake", &missing)
        .unwrap()
        .is_empty());

    assert!(list_remote_dirs(&env.rclone, &env.paths, "fake", "a/../b").is_err());
    assert!(list_remote_dirs(&env.rclone, &env.paths, "-bad", &root).is_err());
}

#[test]
fn the_preview_counts_without_copying_and_does_not_touch_the_status() {
    let Some(env) = env() else { return };
    fs::write(env.src.join("a.txt"), "12345").unwrap();
    fs::create_dir_all(env.src.join("sub")).unwrap();
    fs::write(env.src.join("sub/b.txt"), "123").unwrap();

    // The lock can look taken for a moment because of other test threads
    // forking (see src/lock.rs): retry as the pipeline tests do.
    let mut preview = None;
    for _ in 0..100 {
        let p = run_preview(&env.paths, None, &env.job()).unwrap();
        if p.error
            .as_ref()
            .is_none_or(|e| !e.message.contains("running right now"))
        {
            preview = Some(p);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let preview = preview.unwrap();
    assert_eq!(preview.status, PreviewStatus::Done, "{preview:?}");
    assert_eq!(preview.would_copy_files, 2);
    assert_eq!(preview.would_copy_bytes, 8);
    assert_eq!(preview.would_delete_files, 0);
    assert!(
        fs::read_dir(&env.dst).unwrap().next().is_none(),
        "nothing copied"
    );
    assert!(!env.paths.status_file().exists());
}

#[test]
fn the_preview_of_an_empty_source_is_a_clear_failure() {
    let Some(env) = env() else { return };
    let preview = run_preview(&env.paths, None, &env.job()).unwrap();
    assert_eq!(preview.status, PreviewStatus::Failed);
    assert_eq!(preview.error.unwrap().kind, ErrorKind::SourceUnavailable);
}

#[test]
fn a_real_run_shows_up_in_the_journal() {
    let Some(env) = env() else { return };
    fs::write(env.src.join("a.txt"), "hello").unwrap();
    fs::write(env.src.join("b.txt"), "world").unwrap();
    let job = env.job();

    let locator = PathLocator::from_env(None);
    let ctx = RunContext {
        paths: &env.paths,
        locator: &locator,
        network: &Online,
        metered: &Online,
    };
    let mut done = false;
    for _ in 0..100 {
        match run_job(&ctx, &job, RunKind::Real).unwrap() {
            RunResult::AlreadyRunning => std::thread::sleep(std::time::Duration::from_millis(20)),
            _ => {
                done = true;
                break;
            }
        }
    }
    assert!(done);

    let runs = list_runs(&env.paths, Some("test"), 10);
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0].state, RunState::Ok);
    assert_eq!(runs[0].transferred_files, 2);
    assert!(!runs[0].dry_run);

    let detail = run_detail(&env.paths, "test", &runs[0].started_at).unwrap();
    assert!(detail.command.unwrap().contains("rclone"));
    assert!(detail.report.contains("Result: ok (exit code 0)"));
}

#[test]
fn a_job_not_saved_yet_can_be_previewed_once_it_has_a_provisional_id() {
    let Some(env) = env() else { return };
    fs::write(env.src.join("a.txt"), "12345").unwrap();
    let mut job = env.job();
    job.id = String::new(); // what the wizard sends before "Create"

    // Without an id the configuration check refuses the job...
    assert!(run_preview(&env.paths, None, &job).is_err());
    // ...so the app gives it the id that saving will give it.
    let job = cloudsave_core::manage::with_provisional_id(&env.paths, &job);
    assert!(!job.id.is_empty());
    for _ in 0..100 {
        let p = run_preview(&env.paths, None, &job).unwrap();
        if p.error
            .as_ref()
            .is_none_or(|e| !e.message.contains("running right now"))
        {
            assert_eq!(p.status, PreviewStatus::Done, "{p:?}");
            assert_eq!(p.would_copy_files, 1);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("the lock stayed taken");
}
