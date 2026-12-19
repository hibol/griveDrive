//! `cloudsave-cli`: the small program systemd starts to run a backup job.
//!
//! It only reads its arguments, calls `cloudsave-core`, and prints the result.
//! All backup logic lives in the core library (CLAUDE.md, principle 1).

use std::process::ExitCode;

use anyhow::{anyhow, Context, Result};
use clap::{Parser, Subcommand};

use cloudsave_core::config::Config;
use cloudsave_core::network::{NetworkManagerMetered, TcpNetworkCheck};
use cloudsave_core::outcome::RunSummary;
use cloudsave_core::paths::AppPaths;
use cloudsave_core::rclone::{PathLocator, RunKind};
use cloudsave_core::runner::{run_job, NotRunReason, RunContext, RunResult};
use cloudsave_core::scheduler::{fill_next_runs, Scheduler, SystemdScheduler};
use cloudsave_core::status::{JobStatus, StatusStore};
use cloudsave_core::stop::{stop_job, StopResult};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a backup job now (this is what the systemd timer calls).
    Run {
        /// Identifier of the job, as in config.toml.
        job_id: String,
    },
    /// Show what a job would copy or delete, without changing anything.
    DryRun {
        /// Identifier of the job, as in config.toml.
        job_id: String,
    },
    /// Stop a backup that is running (what was already sent stays on Drive).
    Stop {
        /// Identifier of the job, as in config.toml.
        job_id: String,
    },
    /// Show the state of the jobs.
    Status {
        /// Only this job.
        job_id: Option<String>,
        /// Print the raw JSON instead of a summary.
        #[arg(long)]
        json: bool,
    },
    /// Manage the systemd timers that run the jobs.
    Schedule {
        #[command(subcommand)]
        action: ScheduleAction,
    },
    /// Print the version of this program.
    Version,
}

#[derive(Subcommand)]
enum ScheduleAction {
    /// Create, update or remove the timers so they match config.toml.
    Apply,
    /// Remove the timer of one job (a backup in progress keeps running).
    Remove {
        /// Identifier of the job.
        job_id: String,
    },
    /// Show, for every job, whether its timer is active and when it runs next.
    Status,
}

fn main() -> ExitCode {
    // Messages go to stderr, which systemd records in the user journal.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(tracing::Level::INFO)
        .without_time()
        .init();

    match run(Cli::parse()) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            // `{:#}` prints the whole chain: "cannot read config: no such file".
            eprintln!("error: {error:#}");
            ExitCode::from(2)
        }
    }
}

/// Returns the exit code: 0 fine, 1 the backup failed, 2 the program could not
/// even start the job (bad config, unknown job...).
fn run(cli: Cli) -> Result<u8> {
    match cli.command {
        Command::Version => {
            println!("{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
            Ok(0)
        }
        Command::Run { job_id } => run_command(&job_id, RunKind::Real),
        Command::DryRun { job_id } => run_command(&job_id, RunKind::DryRun),
        Command::Stop { job_id } => stop_command(&job_id),
        Command::Status { job_id, json } => status_command(job_id.as_deref(), json),
        Command::Schedule { action } => schedule_command(action),
    }
}

fn run_command(job_id: &str, kind: RunKind) -> Result<u8> {
    let paths = AppPaths::from_env()?;
    let config = Config::load(&paths).context("cannot load the configuration")?;
    let job = config.job(job_id).ok_or_else(|| {
        anyhow!(
            "no job '{job_id}' in {} (known jobs: {})",
            paths.config_file().display(),
            known_ids(&config)
        )
    })?;

    let locator = PathLocator::from_env(config.settings.rclone_path.clone());
    let network = TcpNetworkCheck::google_drive();
    let ctx = RunContext {
        paths: &paths,
        locator: &locator,
        network: &network,
        metered: &NetworkManagerMetered,
    };

    let result = run_job(&ctx, job, kind)?;
    print_result(job_id, kind, &result);
    // An exit code is a number between 0 and 255; ours are 0 or 1.
    Ok(u8::try_from(result.exit_code()).unwrap_or(1))
}

fn stop_command(job_id: &str) -> Result<u8> {
    let paths = AppPaths::from_env()?;
    match stop_job(&paths, job_id)? {
        StopResult::NotRunning => println!("job '{job_id}' is not running"),
        StopResult::Requested => println!("job '{job_id}': stop requested, rclone is ending"),
    }
    Ok(0)
}

fn known_ids(config: &Config) -> String {
    if config.jobs.is_empty() {
        return "none".to_string();
    }
    let ids: Vec<&str> = config.jobs.iter().map(|j| j.id.as_str()).collect();
    ids.join(", ")
}

fn print_result(job_id: &str, kind: RunKind, result: &RunResult) {
    match result {
        RunResult::AlreadyRunning => println!("job '{job_id}' is already running"),
        RunResult::NotRun(reason) => {
            let why = match reason {
                NotRunReason::Disabled => "it is disabled",
                NotRunReason::Paused => "it is paused",
                NotRunReason::Offline => "no network (will retry at the next run)",
                NotRunReason::Metered => "the connection is metered (will retry at the next run)",
            };
            println!("job '{job_id}' was not run: {why}");
        }
        RunResult::Failed(info) => {
            eprintln!("job '{job_id}' failed: {}", info.message);
        }
        RunResult::Finished { outcome, summary } => {
            if kind == RunKind::DryRun {
                print_preview(job_id, summary);
                return;
            }
            println!(
                "job '{job_id}' finished: {} ({} files transferred, {} errors)",
                outcome.state.as_str(),
                outcome.transferred_files,
                outcome.errors
            );
            if let Some(error) = &outcome.error {
                eprintln!("  {}", error.message);
            }
            for problem in summary.file_errors.iter().take(10) {
                eprintln!("  {}: {}", problem.object, problem.message);
            }
        }
    }
}

fn print_preview(job_id: &str, summary: &RunSummary) {
    println!("Preview for job '{job_id}' (nothing was changed):");
    println!(
        "  would copy {} files ({})",
        summary.would_copy_files,
        format_bytes(summary.would_copy_bytes)
    );
    if summary.would_delete_files > 0 {
        println!("  would DELETE {} files", summary.would_delete_files);
    }
    for (action, object) in &summary.samples {
        println!("  {action:<6} {object}");
    }
    let listed = summary.samples.len() as u64;
    let total = summary.would_copy_files + summary.would_delete_files;
    if total > listed {
        println!("  ... and {} more", total - listed);
    }
    for problem in summary.file_errors.iter().take(10) {
        eprintln!("  {}: {}", problem.object, problem.message);
    }
}

/// The systemd scheduler. The units it writes call *this* executable, so the
/// timer keeps working whatever the current directory is.
fn systemd_scheduler(paths: &AppPaths) -> Result<SystemdScheduler> {
    let me = std::env::current_exe().context("cannot find the path of this program")?;
    Ok(SystemdScheduler::new(paths, me))
}

fn schedule_command(action: ScheduleAction) -> Result<u8> {
    let paths = AppPaths::from_env()?;
    let scheduler = systemd_scheduler(&paths)?;
    match action {
        ScheduleAction::Apply => {
            let config = Config::load(&paths).context("cannot load the configuration")?;
            scheduler.apply_all(&config)?;
            print_timers(&config, &scheduler)?;
        }
        ScheduleAction::Remove { job_id } => {
            scheduler.remove(&job_id)?;
            println!("timer of job '{job_id}' removed");
        }
        ScheduleAction::Status => {
            let config = Config::load(&paths).context("cannot load the configuration")?;
            print_timers(&config, &scheduler)?;
        }
    }
    Ok(0)
}

fn print_timers(config: &Config, scheduler: &dyn Scheduler) -> Result<()> {
    if config.jobs.is_empty() {
        println!("no job in the configuration");
    }
    for job in &config.jobs {
        let info = scheduler.timer_info(&job.id)?;
        let text = match (info.active, &info.next_run) {
            (true, Some(next)) => format!("timer active, next run {next}"),
            (true, None) => "timer active".to_string(),
            (false, _) if !job.enabled => "no timer (job disabled)".to_string(),
            (false, _) if info.installed => "timer installed but not active".to_string(),
            (false, _) => "no timer (run 'schedule apply')".to_string(),
        };
        println!("{}: {text}", job.id);
    }
    Ok(())
}

fn status_command(job_id: Option<&str>, json: bool) -> Result<u8> {
    let paths = AppPaths::from_env()?;
    let mut file = StatusStore::new(&paths).read_effective()?;
    // The next run lives in systemd, not in status.json. If systemd cannot
    // answer, the field stays empty.
    if let Ok(scheduler) = systemd_scheduler(&paths) {
        fill_next_runs(&mut file, &scheduler);
    }
    if let Some(id) = job_id {
        // An unknown job simply has not run yet.
        let status = file.jobs.remove(id).unwrap_or_default();
        file.jobs.clear();
        file.jobs.insert(id.to_string(), status);
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&file)?);
        return Ok(0);
    }
    if file.jobs.is_empty() {
        println!("no job has run yet");
    }
    for (id, status) in &file.jobs {
        println!("{id}: {}", describe(status));
    }
    Ok(0)
}

fn describe(status: &JobStatus) -> String {
    let mut text = status.state.as_str().to_string();
    if let Some(progress) = &status.progress {
        text.push_str(&format!(
            " ({} of {})",
            format_bytes(progress.bytes),
            format_bytes(progress.total_bytes)
        ));
    }
    if let Some(next) = &status.next_run {
        text.push_str(&format!(", next run {next}"));
    }
    if let Some(finished) = &status.finished_at {
        text.push_str(&format!(", finished {finished}"));
    }
    if let Some(result) = &status.last_result {
        text.push_str(&format!(
            ", {} files transferred, {} errors",
            result.transferred_files, result.errors
        ));
    }
    if let Some(error) = &status.last_error {
        text.push_str(&format!(" - {}", error.message));
    }
    text
}

/// `1536` -> `1.5 KiB`.
fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes_for_humans() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1536), "1.5 KiB");
        assert_eq!(format_bytes(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }
}
