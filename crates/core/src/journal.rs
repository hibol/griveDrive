//! The journal: past runs, read back from the log files (SPEC.md §5.2).
//!
//! The runner writes one marker line at the start of each run
//! (`# <time> run job '<id>' with rclone <version>`) and one at the end
//! (`# finished: state=ok, exit code=Some(0)`), with rclone's own lines in
//! between. We split the files at those markers. A run with a start but no end
//! was cut short (power cut, `kill -9`): it is shown as interrupted.

use std::fs;

use serde::Serialize;

use crate::lock::JobLock;
use crate::outcome::RunSummary;
use crate::paths::AppPaths;
use crate::rclone::parse_line;
use crate::status::RunState;

/// One run, as listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunRecord {
    pub job_id: String,
    /// RFC 3339, as written by the runner. With `job_id`, it identifies the run.
    pub started_at: String,
    /// A preview (`dry-run`) rather than a real backup.
    pub dry_run: bool,
    pub state: RunState,
    pub exit_code: Option<i32>,
    pub transferred_files: u64,
    pub file_errors: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileIssue {
    pub object: String,
    pub message: String,
}

/// Everything about one run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RunDetail {
    pub record: RunRecord,
    /// The rclone command line, as logged (no secret in it).
    pub command: Option<String>,
    /// The first files that could not be saved (the count is in `record`).
    pub file_issues: Vec<FileIssue>,
    /// Messages about the run as a whole.
    pub messages: Vec<String>,
    /// Text ready to paste in a bug report or a message.
    pub report: String,
}

/// A run found in a log, with what we learned from its lines.
struct ParsedRun {
    record: RunRecord,
    command: Option<String>,
    summary: RunSummary,
}

/// Cut the text of one log file into runs, oldest first.
fn parse_log(text: &str) -> Vec<ParsedRun> {
    let mut runs: Vec<ParsedRun> = Vec::new();
    for line in text.lines() {
        if let Some((started_at, dry_run, job_id)) = parse_start(line) {
            runs.push(ParsedRun {
                record: RunRecord {
                    job_id,
                    started_at,
                    dry_run,
                    // Until we see the end marker, the run counts as cut short.
                    state: RunState::Interrupted,
                    exit_code: None,
                    transferred_files: 0,
                    file_errors: 0,
                },
                command: None,
                summary: RunSummary::default(),
            });
            continue;
        }
        let Some(run) = runs.last_mut() else {
            continue; // lines before the first marker
        };
        if let Some(command) = line.strip_prefix("# command: ") {
            run.command = Some(command.to_string());
        } else if let Some(rest) = line.strip_prefix("# finished: ") {
            let (state, exit_code) = parse_finish(rest);
            run.record.state = state;
            run.record.exit_code = exit_code;
        } else if !line.starts_with('#') {
            run.summary.record(parse_line(line));
        }
    }
    for run in runs.iter_mut() {
        let stats = run.summary.last_stats.as_ref();
        run.record.transferred_files = stats.map_or(0, |s| s.transfers);
        run.record.file_errors = run.summary.file_error_count;
    }
    runs
}

/// `# 2026-12-16T11:45:09+01:00 run job 'data' with rclone v1.60.1`
fn parse_start(line: &str) -> Option<(String, bool, String)> {
    let rest = line.strip_prefix("# ")?;
    let mut words = rest.split_whitespace();
    let started_at = words.next()?;
    let dry_run = match words.next()? {
        "run" => false,
        "dry-run" => true,
        _ => return None,
    };
    if words.next()? != "job" {
        return None;
    }
    let job_id = words.next()?.trim_matches('\'');
    // A real timestamp starts with a digit: this keeps arbitrary "# ..." lines out.
    if !started_at.starts_with(|c: char| c.is_ascii_digit()) || job_id.is_empty() {
        return None;
    }
    Some((started_at.to_string(), dry_run, job_id.to_string()))
}

/// `state=ok, exit code=Some(0)`. Older logs wrote `state=Ok`.
fn parse_finish(text: &str) -> (RunState, Option<i32>) {
    let value = |key: &str| {
        text.split(',')
            .find_map(|part| part.trim().strip_prefix(key))
            .map(str::to_string)
    };
    let state = value("state=")
        .and_then(|name| state_from_name(&name))
        .unwrap_or(RunState::Error);
    let exit_code = value("exit code=").and_then(|code| {
        code.trim_start_matches("Some(")
            .trim_end_matches(')')
            .parse()
            .ok()
    });
    (state, exit_code)
}

fn state_from_name(name: &str) -> Option<RunState> {
    let all = [
        RunState::Idle,
        RunState::Running,
        RunState::Ok,
        RunState::Warning,
        RunState::Error,
        RunState::Paused,
        RunState::Offline,
        RunState::QuotaDeferred,
        RunState::Interrupted,
    ];
    all.into_iter()
        .find(|s| s.as_str() == name || format!("{s:?}") == name)
}

/// Log files, newest first (by the date in the file name).
fn log_files(paths: &AppPaths) -> Vec<std::path::PathBuf> {
    let Ok(entries) = fs::read_dir(paths.log_dir()) else {
        return Vec::new();
    };
    let mut files: Vec<(String, std::path::PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let stem = name.strip_suffix(".log")?;
            // "<job>-YYYY-MM-DD": the date is the last ten characters.
            let date = stem.get(stem.len().checked_sub(10)?..)?.to_string();
            Some((date, entry.path()))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    files.into_iter().map(|(_, path)| path).collect()
}

/// The most recent runs, newest first. `job_id` limits the list to one job.
pub fn list_runs(paths: &AppPaths, job_id: Option<&str>, limit: usize) -> Vec<RunRecord> {
    let mut records: Vec<RunRecord> = Vec::new();
    for file in log_files(paths) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let mut runs = parse_log(&text);
        runs.reverse();
        records.extend(
            runs.into_iter()
                .map(|run| run.record)
                .filter(|record| job_id.is_none_or(|id| record.job_id == id)),
        );
        if records.len() >= limit {
            break;
        }
    }
    // Several files can hold runs of the same time range: order by start time.
    records.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    records.truncate(limit);
    mark_running(paths, &mut records);
    records
}

/// A run without an end marker is "running" when it is the newest of a job
/// whose lock is held, and "interrupted" otherwise.
fn mark_running(paths: &AppPaths, records: &mut [RunRecord]) {
    let mut seen_jobs: Vec<String> = Vec::new();
    for record in records.iter_mut() {
        let newest_of_job = !seen_jobs.contains(&record.job_id);
        if newest_of_job {
            seen_jobs.push(record.job_id.clone());
            let unfinished = record.state == RunState::Interrupted && record.exit_code.is_none();
            if unfinished && JobLock::is_held(paths, &record.job_id).unwrap_or(false) {
                record.state = RunState::Running;
            }
        }
    }
}

/// The detail of one run, found by job and start time.
pub fn run_detail(paths: &AppPaths, job_id: &str, started_at: &str) -> Option<RunDetail> {
    for file in log_files(paths) {
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let found = parse_log(&text)
            .into_iter()
            .find(|run| run.record.job_id == job_id && run.record.started_at == started_at);
        if let Some(run) = found {
            let mut records = [run.record.clone()];
            mark_running(paths, &mut records);
            let [record] = records;
            return Some(detail_of(ParsedRun { record, ..run }));
        }
    }
    None
}

fn detail_of(run: ParsedRun) -> RunDetail {
    let file_issues: Vec<FileIssue> = run
        .summary
        .file_errors
        .iter()
        .map(|p| FileIssue {
            object: p.object.clone(),
            message: p.message.clone(),
        })
        .collect();
    let messages = run.summary.global_messages.clone();
    let report = build_report(&run.record, &file_issues, &messages);
    RunDetail {
        record: run.record,
        command: run.command,
        file_issues,
        messages,
        report,
    }
}

fn build_report(record: &RunRecord, issues: &[FileIssue], messages: &[String]) -> String {
    let mut out = String::new();
    out.push_str("CloudSave run report\n");
    out.push_str(&format!("Job: {}\n", record.job_id));
    out.push_str(&format!("Started: {}\n", record.started_at));
    out.push_str(&format!(
        "Type: {}\n",
        if record.dry_run { "preview" } else { "backup" }
    ));
    let code = record
        .exit_code
        .map_or(String::from("none"), |c| c.to_string());
    out.push_str(&format!(
        "Result: {} (exit code {code})\n",
        record.state.as_str()
    ));
    out.push_str(&format!(
        "Files transferred: {}\n",
        record.transferred_files
    ));
    out.push_str(&format!("Files with errors: {}\n", record.file_errors));
    if !issues.is_empty() {
        out.push_str("\nFiles that could not be saved:\n");
        for issue in issues {
            out.push_str(&format!("- {}: {}\n", issue.object, issue.message));
        }
        if record.file_errors > issues.len() as u64 {
            out.push_str(&format!(
                "- ... and {} more\n",
                record.file_errors - issues.len() as u64
            ));
        }
    }
    if !messages.is_empty() {
        out.push_str("\nMessages:\n");
        for message in messages {
            out.push_str(&format!("- {message}\n"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn paths(dir: &Path) -> AppPaths {
        AppPaths::with_roots(&dir.join("config"), &dir.join("state"))
    }

    fn write_log(paths: &AppPaths, name: &str, text: &str) {
        fs::create_dir_all(paths.log_dir()).unwrap();
        fs::write(paths.log_dir().join(name), text).unwrap();
    }

    const STATS_OK: &str = r#"{"level":"info","msg":"x","stats":{"bytes":10,"totalBytes":10,"transfers":3,"totalTransfers":3,"errors":0},"time":"t"}"#;
    const FILE_ERROR: &str = r#"{"level":"error","msg":"Failed to copy: permission denied","object":"docs/secret.txt","time":"t"}"#;

    fn two_runs() -> String {
        format!(
            "# 2026-12-16T10:00:00+01:00 run job 'data' with rclone v1.60.1\n\
             # command: rclone copy /src gdrive:B --config /c\n\
             {STATS_OK}\n\
             # finished: state=ok, exit code=Some(0)\n\
             # 2026-12-16T12:00:00+01:00 run job 'data' with rclone v1.60.1\n\
             {FILE_ERROR}\n\
             {STATS_OK}\n\
             # finished: state=warning, exit code=Some(1)\n"
        )
    }

    #[test]
    fn splits_a_log_into_runs_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        write_log(&paths, "data-2026-12-16.log", &two_runs());
        let runs = list_runs(&paths, None, 10);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].started_at, "2026-12-16T12:00:00+01:00");
        assert_eq!(runs[0].state, RunState::Warning);
        assert_eq!(runs[0].file_errors, 1);
        assert_eq!(runs[0].exit_code, Some(1));
        assert_eq!(runs[1].state, RunState::Ok);
        assert_eq!(runs[1].transferred_files, 3);
    }

    #[test]
    fn a_run_without_an_end_is_interrupted() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        write_log(
            &paths,
            "data-2026-12-16.log",
            "# 2026-12-16T10:00:00+01:00 run job 'data' with rclone v1.60.1\n",
        );
        let runs = list_runs(&paths, None, 10);
        assert_eq!(runs[0].state, RunState::Interrupted);
    }

    #[test]
    fn the_unfinished_run_of_a_locked_job_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        write_log(
            &paths,
            "data-2026-12-16.log",
            "# 2026-12-16T10:00:00+01:00 run job 'data' with rclone v1.60.1\n",
        );
        let _lock = JobLock::try_acquire(&paths, "data").unwrap().unwrap();
        // A lock held by this process, seen through another file descriptor.
        let runs = list_runs(&paths, None, 10);
        assert_eq!(runs[0].state, RunState::Running);
    }

    #[test]
    fn jobs_with_dashes_do_not_get_mixed_up() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        write_log(
            &paths,
            "data-2-2026-12-16.log",
            "# 2026-12-16T09:00:00+01:00 run job 'data-2' with rclone v1\n# finished: state=ok, exit code=Some(0)\n",
        );
        write_log(&paths, "data-2026-12-16.log", &two_runs());
        assert_eq!(list_runs(&paths, Some("data"), 10).len(), 2);
        assert_eq!(list_runs(&paths, Some("data-2"), 10).len(), 1);
        assert_eq!(list_runs(&paths, None, 10).len(), 3);
    }

    #[test]
    fn the_limit_keeps_the_newest_and_old_state_names_still_parse() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        write_log(
            &paths,
            "data-2026-12-15.log",
            "# 2026-12-15T10:00:00+01:00 run job 'data' with rclone v1\n# finished: state=QuotaDeferred, exit code=Some(7)\n",
        );
        write_log(&paths, "data-2026-12-16.log", &two_runs());
        let runs = list_runs(&paths, None, 2);
        assert_eq!(runs.len(), 2);
        assert!(runs.iter().all(|r| r.started_at.starts_with("2026-12-16")));
        let all = list_runs(&paths, None, 10);
        assert_eq!(all[2].state, RunState::QuotaDeferred);
    }

    #[test]
    fn the_detail_has_the_files_in_error_and_a_report() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        write_log(&paths, "data-2026-12-16.log", &two_runs());
        let detail = run_detail(&paths, "data", "2026-12-16T12:00:00+01:00").unwrap();
        assert_eq!(detail.file_issues.len(), 1);
        assert_eq!(detail.file_issues[0].object, "docs/secret.txt");
        assert!(detail.report.contains("Result: warning (exit code 1)"));
        assert!(detail.report.contains("- docs/secret.txt: "));
        let first = run_detail(&paths, "data", "2026-12-16T10:00:00+01:00").unwrap();
        assert_eq!(
            first.command.as_deref(),
            Some("rclone copy /src gdrive:B --config /c")
        );
        assert!(run_detail(&paths, "data", "nope").is_none());
    }

    #[test]
    fn dry_runs_are_labelled_and_junk_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(dir.path());
        write_log(
            &paths,
            "data-2026-12-16.log",
            "garbage before\n# not a marker\n# 2026-12-16T10:00:00+01:00 dry-run job 'data' with rclone v1\nplain text line\n# finished: state=ok, exit code=Some(0)\n",
        );
        let runs = list_runs(&paths, None, 10);
        assert_eq!(runs.len(), 1);
        assert!(runs[0].dry_run);
        let detail = run_detail(&paths, "data", &runs[0].started_at).unwrap();
        assert!(detail.report.contains("Type: preview"));
    }

    #[test]
    fn no_log_folder_gives_an_empty_journal() {
        let dir = tempfile::tempdir().unwrap();
        assert!(list_runs(&paths(dir.path()), None, 10).is_empty());
    }
}
