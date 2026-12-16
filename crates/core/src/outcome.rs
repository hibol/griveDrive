//! Turning what rclone did into a final state (SPEC.md §4.5 step 7, §6).
//!
//! The exit code alone is not enough: code 1 covers both "one file was
//! unreadable" (a `warning`) and "unknown remote" (an `error`). We therefore
//! also look at what the log said (docs/spikes.md §3.2).

use crate::rclone::{redact_secrets, LogEvent, Stats};
use crate::status::{ErrorInfo, ErrorKind, RunState};

/// How many text lines and examples we keep: enough for a report, bounded so a
/// run with millions of errors cannot exhaust memory.
const MAX_KEPT_LINES: usize = 20;
const MAX_SAMPLES: usize = 50;
const MAX_LINE_LEN: usize = 400;

/// A file rclone could not process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileProblem {
    pub object: String,
    pub message: String,
}

/// Everything we learn from the log while rclone runs.
#[derive(Debug, Clone, Default)]
pub struct RunSummary {
    /// The most recent `stats` line (progress, then final counters).
    pub last_stats: Option<Stats>,
    /// Errors attached to a file (kept up to a limit; the count is `file_error_count`).
    pub file_errors: Vec<FileProblem>,
    pub file_error_count: u64,
    /// Error lines and plain-text lines that concern the whole run.
    pub global_messages: Vec<String>,
    /// Dry run: what would be copied or deleted.
    pub would_copy_files: u64,
    pub would_copy_bytes: u64,
    pub would_delete_files: u64,
    /// Dry run: a few `(action, object)` examples for the preview.
    pub samples: Vec<(String, String)>,
}

impl RunSummary {
    /// Account for one interpreted log line.
    pub fn record(&mut self, event: LogEvent) {
        match event {
            LogEvent::Stats(stats) => self.last_stats = Some(stats),
            LogEvent::FileError { object, message } => {
                self.file_error_count += 1;
                if self.file_errors.len() < MAX_KEPT_LINES {
                    self.file_errors.push(FileProblem {
                        object,
                        message: clean(&message),
                    });
                }
            }
            LogEvent::Skipped {
                action,
                object,
                size,
            } => {
                if action == "delete" {
                    self.would_delete_files += 1;
                } else {
                    self.would_copy_files += 1;
                    self.would_copy_bytes += size;
                }
                if self.samples.len() < MAX_SAMPLES {
                    self.samples.push((action, object));
                }
            }
            LogEvent::Error { message } | LogEvent::Text(message) => {
                if self.global_messages.len() < MAX_KEPT_LINES && !message.trim().is_empty() {
                    self.global_messages.push(clean(&message));
                }
            }
            LogEvent::Other => {}
        }
    }

    /// All the text that could explain a failure, lower-cased, for matching.
    fn searchable_text(&self) -> String {
        let mut text = self.global_messages.join("\n");
        if let Some(last) = self.last_stats.as_ref().and_then(|s| s.last_error.as_ref()) {
            text.push('\n');
            text.push_str(last);
        }
        text.to_lowercase()
    }

    fn error_count(&self) -> u64 {
        let from_stats = self.last_stats.as_ref().map_or(0, |s| s.errors);
        from_stats.max(self.file_error_count)
    }

    fn transferred_files(&self) -> u64 {
        self.last_stats.as_ref().map_or(0, |s| s.transfers)
    }
}

/// Strip secrets and cap the length of a line before keeping it.
fn clean(line: &str) -> String {
    let redacted = redact_secrets(line.trim());
    match redacted.char_indices().nth(MAX_LINE_LEN) {
        Some((cut, _)) => format!("{}...", &redacted[..cut]),
        None => redacted,
    }
}

/// Final state of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub state: RunState,
    pub error: Option<ErrorInfo>,
    pub transferred_files: u64,
    pub errors: u64,
}

// Fragments of rclone / Google messages, compared in lower case.
//
// UNVERIFIED against a real Drive account: Google does not document these
// messages (docs/spikes.md §3.2). They come from rclone's documentation and
// must be confirmed during the guided manual test (SPEC.md §8.1).
pub(crate) const TOKEN_MARKERS: [&str; 3] =
    ["invalid_grant", "maybe it has expired", "config reconnect"];
const QUOTA_MARKERS: [&str; 4] = [
    "uploadlimitexceeded",
    "upload limit",
    "ratelimitexceeded",
    "rate limit exceeded",
];

/// Decide the final state from rclone's exit code and the log summary.
///
/// `exit_code` is `None` when the process was killed by a signal.
pub fn classify(exit_code: Option<i32>, summary: &RunSummary) -> Outcome {
    let errors = summary.error_count();
    let transferred_files = summary.transferred_files();
    let text = summary.searchable_text();
    let first_message = || {
        summary
            .global_messages
            .last()
            .cloned()
            .or_else(|| summary.file_errors.first().map(|f| f.message.clone()))
            .unwrap_or_default()
    };
    let error = |kind: ErrorKind, message: String| Outcome {
        state: RunState::Error,
        error: Some(ErrorInfo { kind, message }),
        transferred_files,
        errors,
    };
    let finished = |state: RunState| Outcome {
        state,
        error: None,
        transferred_files,
        errors,
    };

    let Some(code) = exit_code else {
        return finished(RunState::Interrupted);
    };

    if code != 0 && TOKEN_MARKERS.iter().any(|m| text.contains(m)) {
        return error(ErrorKind::TokenExpired, first_message());
    }

    match code {
        0 if errors == 0 => finished(RunState::Ok),
        // A success code with errors recorded should not happen; be honest anyway.
        0 => finished(RunState::Warning),
        // 128 + signal number: the process was stopped (SIGINT = 130, SIGTERM = 143).
        130 | 143 => finished(RunState::Interrupted),
        1 if summary.file_error_count > 0 => finished(RunState::Warning),
        1 if text.contains("didn't find section in config file") => error(
            ErrorKind::RemoteConfig,
            "the remote is not defined in rclone.conf".to_string(),
        ),
        3 => error(ErrorKind::RemoteConfig, "directory not found".to_string()),
        7 if text.contains("max-delete") => error(
            ErrorKind::MaxDelete,
            "stopped: more files to delete than the max-delete limit".to_string(),
        ),
        7 if QUOTA_MARKERS.iter().any(|m| text.contains(m)) => Outcome {
            state: RunState::QuotaDeferred,
            error: None,
            transferred_files,
            errors,
        },
        _ => error(
            ErrorKind::Rclone,
            format!("rclone exited with code {code}: {}", first_message()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone::parse_line;

    /// Build a summary by feeding it log lines, as the runner does.
    fn summary_of(lines: &[&str]) -> RunSummary {
        let mut summary = RunSummary::default();
        for line in lines {
            summary.record(parse_line(line));
        }
        summary
    }

    const STATS_OK: &str =
        r#"{"level":"info","msg":"x","stats":{"errors":0,"transfers":3,"totalTransfers":3}}"#;
    const STATS_ONE_ERROR: &str = r#"{"level":"info","msg":"x","stats":{"errors":1,"transfers":1,"lastError":"permission denied"}}"#;
    const FILE_ERROR: &str = r#"{"level":"error","msg":"Failed to copy: failed to open source object: permission denied","object":"secret.txt"}"#;

    #[test]
    fn exit_0_without_errors_is_ok() {
        let outcome = classify(Some(0), &summary_of(&[STATS_OK]));
        assert_eq!(outcome.state, RunState::Ok);
        assert_eq!(outcome.transferred_files, 3);
        assert!(outcome.error.is_none());
    }

    #[test]
    fn exit_0_with_no_log_at_all_is_ok() {
        assert_eq!(
            classify(Some(0), &RunSummary::default()).state,
            RunState::Ok
        );
    }

    #[test]
    fn exit_1_with_a_file_error_is_a_warning() {
        // The real sequence captured in the milestone 1 probe (unreadable file).
        let summary = summary_of(&[
            FILE_ERROR,
            r#"{"level":"error","msg":"Attempt 1/1 failed with 1 errors and: boom"}"#,
            STATS_ONE_ERROR,
            "2026/12/16 10:17:38 Failed to copy: failed to open source object: permission denied",
        ]);
        let outcome = classify(Some(1), &summary);
        assert_eq!(outcome.state, RunState::Warning);
        assert_eq!(outcome.errors, 1);
        assert_eq!(summary.file_errors[0].object, "secret.txt");
    }

    #[test]
    fn exit_1_unknown_remote_is_an_error_not_a_warning() {
        let summary = summary_of(&[
            r#"2026/12/16 10:17:38 Failed to create file system for "nope:x": didn't find section in config file"#,
        ]);
        let outcome = classify(Some(1), &summary);
        assert_eq!(outcome.state, RunState::Error);
        assert_eq!(outcome.error.unwrap().kind, ErrorKind::RemoteConfig);
    }

    #[test]
    fn exit_1_without_any_detail_is_an_error() {
        let outcome = classify(Some(1), &RunSummary::default());
        assert_eq!(outcome.state, RunState::Error);
        assert_eq!(outcome.error.unwrap().kind, ErrorKind::Rclone);
    }

    #[test]
    fn exit_3_is_an_error() {
        let summary = summary_of(&["2026/12/16 Failed to copy: directory not found"]);
        assert_eq!(classify(Some(3), &summary).state, RunState::Error);
    }

    #[test]
    fn exit_7_from_max_delete_is_an_explained_error() {
        let summary = summary_of(&[
            r#"{"level":"error","msg":"Got fatal error on delete: --max-delete threshold reached"}"#,
        ]);
        let outcome = classify(Some(7), &summary);
        assert_eq!(outcome.state, RunState::Error);
        assert_eq!(outcome.error.unwrap().kind, ErrorKind::MaxDelete);
    }

    #[test]
    fn exit_7_from_the_upload_limit_is_deferred_not_failed() {
        // Fabricated from rclone's documentation (not captured, see QUOTA_MARKERS).
        let summary = summary_of(&[
            r#"{"level":"error","msg":"Failed to copy: googleapi: Error 403: User rate limit exceeded., rateLimitExceeded"}"#,
        ]);
        let outcome = classify(Some(7), &summary);
        assert_eq!(outcome.state, RunState::QuotaDeferred);
        assert!(outcome.error.is_none());
    }

    #[test]
    fn a_plain_rate_limit_that_rclone_survives_is_not_an_alarm() {
        // Exit 0 even though the log mentions rate limits: retries did their job.
        let summary = summary_of(&[
            r#"{"level":"warning","msg":"pacer: low level retry 1/20 (error googleapi: Error 403: Rate Limit Exceeded)"}"#,
            STATS_OK,
        ]);
        assert_eq!(classify(Some(0), &summary).state, RunState::Ok);
    }

    #[test]
    fn a_revoked_token_asks_for_reconnection() {
        // Fabricated from rclone's documentation.
        let summary = summary_of(&[
            r#"2026/12/16 Failed to create file system: couldn't fetch token - maybe it has expired? - refresh with "rclone config reconnect gdrive:": oauth2: cannot fetch token: 400 Bad Request Response: {"error":"invalid_grant"}"#,
        ]);
        let outcome = classify(Some(1), &summary);
        assert_eq!(outcome.state, RunState::Error);
        assert_eq!(outcome.error.unwrap().kind, ErrorKind::TokenExpired);
    }

    #[test]
    fn signals_mean_interrupted() {
        let empty = RunSummary::default();
        assert_eq!(classify(Some(130), &empty).state, RunState::Interrupted);
        assert_eq!(classify(Some(143), &empty).state, RunState::Interrupted);
        assert_eq!(classify(None, &empty).state, RunState::Interrupted);
    }

    #[test]
    fn unexpected_codes_are_errors_that_name_the_code() {
        let outcome = classify(Some(9), &RunSummary::default());
        assert_eq!(outcome.state, RunState::Error);
        assert!(outcome.error.unwrap().message.contains("code 9"));
    }

    #[test]
    fn dry_run_lines_are_counted_and_sampled() {
        let summary = summary_of(&[
            r#"{"level":"warning","msg":"x","object":"a.txt","size":6,"skipped":"copy"}"#,
            r#"{"level":"warning","msg":"x","object":"b.txt","size":10,"skipped":"copy"}"#,
            r#"{"level":"warning","msg":"x","object":"old.txt","size":5,"skipped":"delete"}"#,
        ]);
        assert_eq!(summary.would_copy_files, 2);
        assert_eq!(summary.would_copy_bytes, 16);
        assert_eq!(summary.would_delete_files, 1);
        assert_eq!(summary.samples.len(), 3);
    }

    #[test]
    fn kept_messages_are_bounded_and_free_of_secrets() {
        let mut summary = RunSummary::default();
        summary.record(LogEvent::Text(format!(
            "oops refresh_token=SUPERSECRET {}",
            "x".repeat(2000)
        )));
        assert!(!summary.global_messages[0].contains("SUPERSECRET"));
        assert!(summary.global_messages[0].len() < 500);
        for i in 0..1000 {
            summary.record(LogEvent::Text(format!("line {i}")));
            summary.record(LogEvent::FileError {
                object: format!("f{i}"),
                message: "e".into(),
            });
        }
        assert!(summary.global_messages.len() <= MAX_KEPT_LINES);
        assert!(summary.file_errors.len() <= MAX_KEPT_LINES);
        assert_eq!(summary.file_error_count, 1000, "the count stays exact");
    }
}
