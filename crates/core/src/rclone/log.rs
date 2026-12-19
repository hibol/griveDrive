//! Reading rclone's `--use-json-log` output, one line at a time.
//!
//! The stream is *mostly* JSON, but rclone writes its final fatal message as
//! plain text (`2026/12/16 10:17:38 Failed to copy: ...`, docs/spikes.md §3.1).
//! A line we cannot read as JSON is therefore normal and is kept as text.

use serde::Deserialize;

/// One entry of the `transferring` list in rclone's stats: a file being sent
/// right now. Verified with rclone 1.60.1 (docs/spikes.md): the list is absent
/// when nothing is being transferred, and `name` is the path relative to the
/// source.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TransferringFile {
    pub name: String,
    pub bytes: i64,
    /// Signed on purpose: rclone uses -1 when it does not know the size, and
    /// an unsigned type would make the whole stats line unreadable.
    pub size: i64,
}

/// The `stats` object rclone prints every `--stats` period.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Stats {
    pub bytes: u64,
    pub total_bytes: u64,
    pub transfers: u64,
    pub total_transfers: u64,
    pub checks: u64,
    pub total_checks: u64,
    pub deletes: u64,
    /// Bytes per second.
    pub speed: f64,
    /// Seconds left; `null` until rclone can compute it.
    pub eta: Option<f64>,
    pub errors: u64,
    pub fatal_error: bool,
    pub retry_error: bool,
    /// Only present when there are errors.
    pub last_error: Option<String>,
    /// Files being transferred at this moment (absent when there are none).
    pub transferring: Vec<TransferringFile>,
}

/// What one line of the log means for us.
#[derive(Debug, Clone, PartialEq)]
pub enum LogEvent {
    /// Periodic statistics (progress and final counters).
    Stats(Stats),
    /// An error attached to one file: the rest of the backup goes on.
    FileError { object: String, message: String },
    /// A `--dry-run` line: `action` is "copy" or "delete", `size` in bytes.
    Skipped {
        action: String,
        object: String,
        size: u64,
    },
    /// An error line that is not about one file (global failure, retry notice).
    Error { message: String },
    /// Any other JSON line (info, notices, individual transfers).
    Other,
    /// A line that is not JSON, e.g. the final `Failed to copy: ...`.
    Text(String),
}

/// The fields we read from a JSON log line; unknown fields are ignored.
#[derive(Deserialize)]
struct RawLine {
    level: Option<String>,
    msg: Option<String>,
    object: Option<String>,
    size: Option<u64>,
    skipped: Option<String>,
    stats: Option<Stats>,
}

/// Interpret one line of rclone's log.
pub fn parse_line(line: &str) -> LogEvent {
    let raw: RawLine = match serde_json::from_str(line) {
        Ok(raw) => raw,
        Err(_) => return LogEvent::Text(line.to_string()),
    };
    if let Some(stats) = raw.stats {
        return LogEvent::Stats(stats);
    }
    let message = raw.msg.unwrap_or_default();
    if let (Some(action), Some(object)) = (raw.skipped, raw.object.clone()) {
        return LogEvent::Skipped {
            action,
            object,
            size: raw.size.unwrap_or(0),
        };
    }
    if raw.level.as_deref() == Some("error") {
        return match raw.object {
            Some(object) => LogEvent::FileError { object, message },
            None => LogEvent::Error { message },
        };
    }
    LogEvent::Other
}

/// Keys whose value must never be written to a log or shown (CLAUDE.md,
/// principle 4). rclone does not print them at INFO level; this is a safety net.
const SECRET_KEYS: [&str; 3] = ["access_token", "refresh_token", "client_secret"];

/// Replace the value of any secret key with `***`, in both `key=value` and
/// JSON (`"key":"value"`, also backslash-escaped) forms.
pub fn redact_secrets(text: &str) -> String {
    // ASCII lower-casing keeps every byte offset identical, so positions found
    // in `lower` are valid in `text`.
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut copied_up_to = 0;
    let mut search_from = 0;

    while let Some((key_start, key)) = next_secret_key(&lower, search_from) {
        let mut at = key_start + key.len();
        search_from = at;
        at = skip_while(&lower, at, |b| matches!(b, b'"' | b'\'' | b'\\'));
        if !matches!(lower.as_bytes().get(at), Some(b':') | Some(b'=')) {
            continue; // the word appears but nothing is assigned to it
        }
        at += 1;
        at = skip_while(&lower, at, |b| {
            matches!(b, b' ' | b'\t' | b'"' | b'\'' | b'\\')
        });
        let value_end = skip_while(&lower, at, |b| {
            !matches!(
                b,
                b'"' | b'\'' | b'\\' | b' ' | b'\t' | b',' | b'}' | b'\n' | b'\r'
            )
        });
        if value_end == at {
            continue;
        }
        out.push_str(&text[copied_up_to..at]);
        out.push_str("***");
        copied_up_to = value_end;
        search_from = value_end;
    }
    out.push_str(&text[copied_up_to..]);
    out
}

/// The secret key that appears first at or after `from`.
fn next_secret_key(lower: &str, from: usize) -> Option<(usize, &'static str)> {
    SECRET_KEYS
        .iter()
        .filter_map(|key| lower[from..].find(key).map(|pos| (from + pos, *key)))
        .min_by_key(|(pos, _)| *pos)
}

/// First index at or after `from` where `keep_going` is false for the byte.
fn skip_while(text: &str, from: usize, keep_going: impl Fn(u8) -> bool) -> usize {
    let mut at = from;
    while let Some(byte) = text.as_bytes().get(at) {
        if !keep_going(*byte) {
            break;
        }
        at += 1;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    // The lines below were captured from rclone 1.60.1 (see docs/spikes.md §3.1
    // and the milestone 1 probe), shortened where noted.

    const STATS_LINE: &str = r#"{"level":"info","msg":"\nTransferred: ...","source":"accounting/stats.go:482","stats":{"bytes":200012,"checks":0,"deletedDirs":0,"deletes":0,"elapsedTime":0.018,"errors":0,"eta":null,"fatalError":false,"renames":0,"retryError":false,"speed":2126887.9,"totalBytes":300000,"totalChecks":0,"totalTransfers":3,"transferTime":0,"transfers":2},"time":"2026-12-16T10:17:31.275227+01:00"}"#;

    // Captured from rclone 1.60.1 with a throttled local copy (spikes.md,
    // milestone 5 probe); the "msg" text is shortened. The second name has a
    // space, an accent and brackets on purpose.
    const STATS_WITH_FILES: &str = r#"{"level":"info","msg":"...","source":"accounting/stats.go:482","stats":{"bytes":21061632,"checks":0,"deletedDirs":0,"deletes":0,"elapsedTime":1.007803488,"errors":0,"eta":null,"fatalError":false,"renames":0,"retryError":false,"speed":0,"totalBytes":188743683,"totalChecks":0,"totalTransfers":4,"transferTime":0,"transferring":[{"bytes":10547200,"eta":null,"group":"global_stats","name":"big1.bin","percentage":16,"size":62914560,"speed":10552964.67,"speedAvg":0},{"bytes":10514432,"eta":null,"group":"global_stats","name":"sub/é [x].txt","percentage":16,"size":62914560,"speed":10520571.35,"speedAvg":0}],"transfers":0},"time":"2026-12-19T11:40:00.000000+01:00"}"#;

    #[test]
    fn reads_the_files_being_transferred() {
        match parse_line(STATS_WITH_FILES) {
            LogEvent::Stats(stats) => {
                assert_eq!(stats.transferring.len(), 2);
                assert_eq!(stats.transferring[0].name, "big1.bin");
                assert_eq!(stats.transferring[0].bytes, 10547200);
                assert_eq!(stats.transferring[0].size, 62914560);
                assert_eq!(stats.transferring[1].name, "sub/é [x].txt");
            }
            other => panic!("expected stats, got {other:?}"),
        }
    }

    #[test]
    fn a_stats_line_without_the_list_has_no_active_files() {
        match parse_line(STATS_LINE) {
            LogEvent::Stats(stats) => assert!(stats.transferring.is_empty()),
            other => panic!("expected stats, got {other:?}"),
        }
    }

    #[test]
    fn an_unknown_size_does_not_make_the_line_unreadable() {
        // rclone reports -1 when it cannot know the size (invented line: the
        // value is documented, not observed).
        let line = r#"{"level":"info","msg":"x","stats":{"transferring":[{"name":"a","bytes":5,"size":-1}]}}"#;
        match parse_line(line) {
            LogEvent::Stats(stats) => assert_eq!(stats.transferring[0].size, -1),
            other => panic!("expected stats, got {other:?}"),
        }
    }

    #[test]
    fn reads_a_stats_line() {
        match parse_line(STATS_LINE) {
            LogEvent::Stats(stats) => {
                assert_eq!(stats.bytes, 200012);
                assert_eq!(stats.total_bytes, 300000);
                assert_eq!(stats.transfers, 2);
                assert_eq!(stats.total_transfers, 3);
                assert_eq!(stats.eta, None);
                assert_eq!(stats.errors, 0);
                assert!(!stats.fatal_error);
                assert_eq!(stats.last_error, None);
                assert!((stats.speed - 2126887.9).abs() < 0.01);
            }
            other => panic!("expected stats, got {other:?}"),
        }
    }

    #[test]
    fn reads_the_last_error_of_a_stats_line() {
        let line = r#"{"level":"info","msg":"x","stats":{"errors":1,"eta":12.5,"lastError":"boom","fatalError":true}}"#;
        match parse_line(line) {
            LogEvent::Stats(stats) => {
                assert_eq!(stats.errors, 1);
                assert_eq!(stats.eta, Some(12.5));
                assert_eq!(stats.last_error.as_deref(), Some("boom"));
                assert!(stats.fatal_error);
            }
            other => panic!("expected stats, got {other:?}"),
        }
    }

    #[test]
    fn reads_a_dry_run_line() {
        let line = r#"{"level":"warning","msg":"Skipped copy as --dry-run is set (size 6)","object":"sub/b c.txt","objectType":"*local.Object","size":6,"skipped":"copy","source":"operations/operations.go:2404","time":"2026-12-16T10:17:31.354998+01:00"}"#;
        assert_eq!(
            parse_line(line),
            LogEvent::Skipped {
                action: "copy".into(),
                object: "sub/b c.txt".into(),
                size: 6
            }
        );
        let delete = r#"{"level":"warning","msg":"Skipped delete as --dry-run is set (size 6)","object":"a.txt","size":6,"skipped":"delete"}"#;
        assert!(matches!(
            parse_line(delete),
            LogEvent::Skipped { action, .. } if action == "delete"
        ));
    }

    #[test]
    fn tells_file_errors_from_global_errors() {
        let file = r#"{"level":"error","msg":"Failed to copy: failed to open source object: permission denied","object":"secret.txt","objectType":"*local.Object"}"#;
        assert!(matches!(
            parse_line(file),
            LogEvent::FileError { object, .. } if object == "secret.txt"
        ));
        let global = r#"{"level":"error","msg":"Attempt 1/1 failed with 1 errors and: boom","source":"cmd/cmd.go:283"}"#;
        assert!(matches!(parse_line(global), LogEvent::Error { .. }));
    }

    #[test]
    fn plain_info_lines_are_just_other() {
        let line = r#"{"level":"info","msg":"Copied (new)","object":"a.txt","objectType":"*local.Object"}"#;
        assert_eq!(parse_line(line), LogEvent::Other);
    }

    #[test]
    fn non_json_lines_are_kept_as_text_without_failing() {
        let line = "2026/12/16 10:17:38 Failed to copy: permission denied";
        assert_eq!(parse_line(line), LogEvent::Text(line.to_string()));
        assert!(matches!(parse_line(""), LogEvent::Text(_)));
        assert!(matches!(parse_line("{\"truncated"), LogEvent::Text(_)));
        // Valid JSON that is not an object must not crash either.
        assert!(matches!(parse_line("42"), LogEvent::Text(_)));
    }

    #[test]
    fn redacts_json_and_key_value_secrets() {
        let json = r#"{"access_token":"ya29.abc","refresh_token":"1//xyz","expiry":"2026"}"#;
        let redacted = redact_secrets(json);
        assert!(
            !redacted.contains("ya29") && !redacted.contains("1//xyz"),
            "{redacted}"
        );
        assert!(
            redacted.contains("expiry"),
            "other fields are kept: {redacted}"
        );

        let pair = redact_secrets("client_secret=GOCSPX-abc rest");
        assert_eq!(pair, "client_secret=*** rest");

        let escaped = redact_secrets(r#"msg: {\"refresh_token\":\"1//xyz\"} end"#);
        assert!(!escaped.contains("1//xyz"), "{escaped}");
        assert!(escaped.ends_with("end"), "{escaped}");
    }

    #[test]
    fn leaves_ordinary_text_untouched() {
        for text in [
            "Failed to copy: invalid token",
            "refresh_token mentioned without a value",
            "uploading é à ü to Drive",
            "",
        ] {
            assert_eq!(redact_secrets(text), text);
        }
    }
}
