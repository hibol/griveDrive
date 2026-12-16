//! Connecting to a Google account through rclone (SPEC.md §4.10).
//!
//! The flow, with the findings of docs/spikes.md §2:
//! 1. `rclone authorize drive` runs a tiny local web server and waits for the
//!    person to approve in a browser; the token is printed on stdout.
//! 2. We write the remote (client + token) straight into our own `rclone.conf`.
//!
//! The OAuth client secret is given to rclone through environment variables,
//! never as an argument (arguments are visible to every process in `ps`), and
//! `rclone.conf` is written with mode 0600. Secrets must never reach a log, an
//! error message or the interface (CLAUDE.md, principle 4).

use std::fmt;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::error::{Error, Result};
use crate::fsutil::write_atomic;
use crate::jobs::validate_remote_name;
use crate::outcome::TOKEN_MARKERS;
use crate::paths::AppPaths;
use crate::rclone::{redact_secrets, Rclone};

/// Scope requested at connection. `drive` sees the whole Drive, which is what
/// backing up into existing folders needs. `drive.file` (only files created by
/// the app) is the candidate for a future shared version (docs/spikes.md §5).
pub const DEFAULT_SCOPE: &str = "drive";

/// The OAuth "client" created by the user in their Google Cloud project.
#[derive(Clone)]
pub struct OAuthClient {
    pub client_id: String,
    pub client_secret: String,
}

// A hand-written `Debug` so that printing a client (`{:?}`) can never leak the
// secret. The derived version would print every field.
impl fmt::Debug for OAuthClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthClient")
            .field("client_id", &self.client_id)
            .field("client_secret", &"***")
            .finish()
    }
}

impl OAuthClient {
    /// Read the JSON file Google lets you download (`client_secret_*.json`).
    pub fn from_google_json(text: &str) -> Result<Self> {
        let invalid = || Error::Auth("this is not a Google OAuth client file".to_string());
        let value: Value = serde_json::from_str(text).map_err(|_| invalid())?;
        // Desktop clients are filed under "installed", web ones under "web".
        let inner = value
            .get("installed")
            .or_else(|| value.get("web"))
            .ok_or_else(invalid)?;
        let field = |name: &str| {
            inner
                .get(name)
                .and_then(Value::as_str)
                .filter(|v| !v.trim().is_empty())
                .map(str::to_string)
        };
        let client = OAuthClient {
            client_id: field("client_id").ok_or_else(invalid)?,
            client_secret: field("client_secret").ok_or_else(invalid)?,
        };
        client.check_values()?;
        Ok(client)
    }

    /// Both values end up in a text file and in the environment: refuse
    /// anything that could break out of a line.
    fn check_values(&self) -> Result<()> {
        let clean = |text: &str| !text.is_empty() && !text.chars().any(|c| c.is_control());
        if clean(&self.client_id) && clean(&self.client_secret) {
            Ok(())
        } else {
            Err(Error::Auth(
                "the OAuth client id or secret is empty or contains a control character"
                    .to_string(),
            ))
        }
    }
}

/// Where the OAuth client comes from. Today the user provides it; a future
/// shared version could ship an embedded one behind the same interface.
pub trait OAuthClientProvider {
    fn client(&self) -> Result<OAuthClient>;
}

/// v1: the client the user created and handed to the application.
pub struct UserProvidedClient(pub OAuthClient);

impl OAuthClientProvider for UserProvidedClient {
    fn client(&self) -> Result<OAuthClient> {
        Ok(self.0.clone())
    }
}

/// Settings of [`authorize`].
pub struct AuthorizeOptions {
    /// Give up if nobody approves in time (a closed tab leaves rclone waiting forever).
    pub timeout: Duration,
    /// Set to `true` from another thread to abort ("Cancel" button).
    pub cancel: Arc<AtomicBool>,
}

impl Default for AuthorizeOptions {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(300),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

/// Run `rclone authorize` and return the token as one line of JSON.
///
/// `on_url` is called with the local address the person must open in a
/// browser. We do not let rclone open it itself so the caller decides how.
pub fn authorize(
    rclone: &Rclone,
    client: &OAuthClient,
    options: &AuthorizeOptions,
    on_url: &mut dyn FnMut(&str),
) -> Result<String> {
    client.check_values()?;
    let mut child = Command::new(&rclone.binary)
        .args(["authorize", "drive", "--auth-no-open-browser"])
        // Never read (or touch) the user's own rclone.conf.
        .args(["--config", "/dev/null"])
        .env("RCLONE_DRIVE_CLIENT_ID", &client.client_id)
        .env("RCLONE_DRIVE_CLIENT_SECRET", &client.client_secret)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Io {
            action: "cannot start",
            path: rclone.binary.clone(),
            source,
        })?;

    // stdout carries the token: collect it in a helper thread.
    let stdout = child.stdout.take();
    let stdout_reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = stdout {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    });

    // stderr carries the messages (and the link): forward lines to this thread.
    let (lines_tx, lines_rx) = mpsc::channel::<String>();
    let stderr = child.stderr.take();
    let stderr_reader = std::thread::spawn(move || {
        if let Some(pipe) = stderr {
            for line in BufReader::new(pipe).lines().map_while(|l| l.ok()) {
                if lines_tx.send(line).is_err() {
                    break;
                }
            }
        }
    });

    let deadline = Instant::now() + options.timeout;
    let mut last_message = String::new();
    let abort = |child: &mut std::process::Child, why: &str| -> Error {
        let _ = child.kill();
        let _ = child.wait();
        Error::Auth(why.to_string())
    };
    loop {
        match lines_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                if let Some(url) = find_local_url(&line) {
                    on_url(url);
                } else {
                    last_message = redact_secrets(&line);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            // rclone closed its messages: it is finishing.
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if options.cancel.load(Ordering::Relaxed) {
            return Err(abort(&mut child, "the connection was cancelled"));
        }
        if Instant::now() >= deadline {
            return Err(abort(
                &mut child,
                "nobody approved the connection in time; please try again",
            ));
        }
    }

    let status = child.wait().map_err(|source| Error::Io {
        action: "cannot wait for",
        path: rclone.binary.clone(),
        source,
    })?;
    let _ = stderr_reader.join();
    let output = stdout_reader.join().unwrap_or_default();
    if !status.success() {
        return Err(Error::Auth(format!(
            "rclone could not complete the connection: {last_message}"
        )));
    }
    extract_token(&output)
}

/// The sign-in link in a line of rclone's messages, if any.
///
/// rclone prints the local address twice: once inside "Make sure your Redirect
/// URL is set to "http://127.0.0.1:53682/" ..." (a reminder, not a link to
/// open) and once as the real link, which ends with `/auth?state=...`. Only
/// the second one must be handed to the caller (found in the real test).
fn find_local_url(line: &str) -> Option<&str> {
    let start = line.find("http://127.0.0.1")?;
    let url = line[start..].split_whitespace().next()?;
    url.contains("/auth?").then_some(url)
}

/// Pull the token out of `rclone authorize`'s output: from the first `{` to the
/// last `}`, whatever decoration rclone prints around it (docs/spikes.md §2.3).
/// A token without a `refresh_token` is useless for unattended backups.
pub fn extract_token(output: &str) -> Result<String> {
    // The error messages below deliberately do not repeat the output.
    let bad = || Error::Auth("rclone did not return a usable token".to_string());
    let start = output.find('{').ok_or_else(bad)?;
    let end = output.rfind('}').ok_or_else(bad)?;
    if end < start {
        return Err(bad());
    }
    let value: Value = serde_json::from_str(&output[start..=end]).map_err(|_| bad())?;
    let has_refresh = value
        .get("refresh_token")
        .and_then(Value::as_str)
        .is_some_and(|t| !t.is_empty());
    if !has_refresh {
        return Err(bad());
    }
    serde_json::to_string(&value).map_err(|_| bad())
}

/// Create or replace the remote `name` in our dedicated `rclone.conf`, keeping
/// every other section as it is. The file is private (0600).
pub fn write_remote(
    paths: &AppPaths,
    name: &str,
    client: &OAuthClient,
    token_json: &str,
) -> Result<()> {
    validate_remote_name(name).map_err(Error::Auth)?;
    client.check_values()?;
    if token_json.chars().any(|c| c.is_control()) {
        return Err(Error::Auth("the token must be a single line".to_string()));
    }

    let path = paths.rclone_conf();
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(Error::Io {
                action: "cannot read",
                path,
                source,
            })
        }
    };
    let section = format!(
        "[{name}]\ntype = drive\nclient_id = {}\nclient_secret = {}\nscope = {DEFAULT_SCOPE}\ntoken = {token_json}\n",
        client.client_id, client.client_secret
    );
    let updated = replace_section(&existing, name, &section);
    write_atomic(&path, updated.as_bytes(), 0o600)
}

/// Replace the `[name]` section of an INI text, or append it. Other sections
/// and comments are copied untouched.
fn replace_section(text: &str, name: &str, new_section: &str) -> String {
    let header = format!("[{name}]");
    let mut kept = String::new();
    let mut inside_target = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            inside_target = trimmed == header;
        }
        if !inside_target {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    let kept = kept.trim_end();
    if kept.is_empty() {
        new_section.to_string()
    } else {
        format!("{kept}\n\n{new_section}")
    }
}

/// Result of [`check_connection`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionStatus {
    Connected,
    /// The token expired or was revoked: offer "Reconnect".
    TokenExpired,
    Failed(String),
}

/// Ask the remote for its quota (`rclone about`), a cheap call that proves the
/// token works.
pub fn check_connection(
    rclone: &Rclone,
    paths: &AppPaths,
    remote: &str,
) -> Result<ConnectionStatus> {
    validate_remote_name(remote).map_err(Error::Auth)?;
    let output = Command::new(&rclone.binary)
        .arg("about")
        .arg(format!("{remote}:"))
        // Do not leave the window waiting for minutes when the network is down.
        .args(["--contimeout", "10s", "--timeout", "20s"])
        .arg("--config")
        .arg(paths.rclone_conf())
        .stdin(Stdio::null())
        .output()
        .map_err(|source| Error::Io {
            action: "cannot run",
            path: rclone.binary.clone(),
            source,
        })?;
    if output.status.success() {
        return Ok(ConnectionStatus::Connected);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lowered = stderr.to_lowercase();
    if TOKEN_MARKERS.iter().any(|marker| lowered.contains(marker)) {
        return Ok(ConnectionStatus::TokenExpired);
    }
    let last_line = stderr.lines().last().unwrap_or("").trim();
    Ok(ConnectionStatus::Failed(redact_secrets(last_line)))
}

/// A remote defined in our `rclone.conf`. Only the name and the type: the
/// rest of the section (token, secret) is never returned.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct RemoteInfo {
    pub name: String,
    pub kind: String,
}

/// One `[section]` of the INI file with its `key = value` lines.
fn parse_sections(text: &str) -> Vec<(String, Vec<(String, String)>)> {
    let mut sections: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            sections.push((name.to_string(), Vec::new()));
        } else if let (Some((_, entries)), Some((key, value))) =
            (sections.last_mut(), line.split_once('='))
        {
            entries.push((key.trim().to_string(), value.trim().to_string()));
        }
    }
    sections
}

fn read_rclone_conf(paths: &AppPaths) -> String {
    // A missing file simply means "no remote yet".
    std::fs::read_to_string(paths.rclone_conf()).unwrap_or_default()
}

/// The remotes of our `rclone.conf`.
pub fn list_remotes(paths: &AppPaths) -> Vec<RemoteInfo> {
    parse_sections(&read_rclone_conf(paths))
        .into_iter()
        .map(|(name, entries)| {
            let kind = entries
                .into_iter()
                .find(|(key, _)| key == "type")
                .map(|(_, value)| value)
                .unwrap_or_default();
            RemoteInfo { name, kind }
        })
        .collect()
}

/// The OAuth client stored for a remote, so that "Reconnect" does not ask for
/// it again. It stays inside the program: nothing returns the secret to the
/// interface.
pub fn read_client(paths: &AppPaths, remote: &str) -> Option<OAuthClient> {
    let (_, entries) = parse_sections(&read_rclone_conf(paths))
        .into_iter()
        .find(|(name, _)| name == remote)?;
    let value = |key: &str| {
        entries
            .iter()
            .find(|(k, v)| k == key && !v.is_empty())
            .map(|(_, v)| v.clone())
    };
    Some(OAuthClient {
        client_id: value("client_id")?,
        client_secret: value("client_secret")?,
    })
}

/// The whole connection: browser authorization, storing the remote, then a
/// check that the token works. `on_url` receives the address to open.
pub fn connect(
    rclone: &Rclone,
    paths: &AppPaths,
    remote: &str,
    client: &OAuthClient,
    options: &AuthorizeOptions,
    on_url: &mut dyn FnMut(&str),
) -> Result<ConnectionStatus> {
    let token = authorize(rclone, client, options, on_url)?;
    write_remote(paths, remote, client, &token)?;
    check_connection(rclone, paths, remote)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone::MIN_VERSION;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    fn client() -> OAuthClient {
        OAuthClient {
            client_id: "12345-abc.apps.googleusercontent.com".into(),
            client_secret: "GOCSPX-super-secret".into(),
        }
    }

    const TOKEN_OUTPUT: &str = "Paste the following into your remote machine --->\n{\"access_token\":\"ya29.fake\",\"token_type\":\"Bearer\",\"refresh_token\":\"1//fake\",\"expiry\":\"2026-12-16T11:00:00+01:00\"}\n<---End paste\n";

    #[test]
    fn debug_output_hides_the_secret() {
        let text = format!("{:?}", client());
        assert!(text.contains("12345-abc"));
        assert!(!text.contains("GOCSPX"), "{text}");
    }

    #[test]
    fn reads_the_file_downloaded_from_google() {
        let installed = r#"{"installed":{"client_id":"id1","project_id":"p","client_secret":"sec1","redirect_uris":["http://localhost"]}}"#;
        let client = OAuthClient::from_google_json(installed).unwrap();
        assert_eq!(
            (client.client_id.as_str(), client.client_secret.as_str()),
            ("id1", "sec1")
        );
        let web = r#"{"web":{"client_id":"id2","client_secret":"sec2"}}"#;
        assert_eq!(OAuthClient::from_google_json(web).unwrap().client_id, "id2");
    }

    #[test]
    fn rejects_files_that_are_not_oauth_clients() {
        for text in [
            "",
            "nope",
            "{}",
            r#"{"installed":{}}"#,
            r#"{"installed":{"client_id":"a"}}"#,
            r#"{"installed":{"client_id":"","client_secret":"b"}}"#,
        ] {
            let error = OAuthClient::from_google_json(text).unwrap_err().to_string();
            assert!(!error.contains("client_secret\":"), "{error}");
        }
    }

    #[test]
    fn extracts_the_token_from_rclone_output() {
        let token = extract_token(TOKEN_OUTPUT).unwrap();
        assert!(token.starts_with('{') && !token.contains('\n'));
        let value: Value = serde_json::from_str(&token).unwrap();
        assert_eq!(value["refresh_token"], "1//fake");
    }

    #[test]
    fn rejects_output_without_a_refresh_token_without_echoing_it() {
        for output in [
            "",
            "no braces here",
            "} backwards {",
            "{\"access_token\":\"ya29.leaky\"}",
            "{\"access_token\":\"ya29.leaky\",\"refresh_token\":\"\"}",
            "{ not json ya29.leaky }",
        ] {
            let error = extract_token(output).unwrap_err().to_string();
            assert!(!error.contains("ya29.leaky"), "{error}");
        }
    }

    #[test]
    fn finds_the_link_in_rclone_messages() {
        let line = "2026/12/16 10:31:21 NOTICE: Please go to the following link: http://127.0.0.1:53682/auth?state=abc_DEF-1";
        assert_eq!(
            find_local_url(line),
            Some("http://127.0.0.1:53682/auth?state=abc_DEF-1")
        );
        assert_eq!(find_local_url("NOTICE: Waiting for code..."), None);
        // The reminder line printed by the real rclone 1.60.1 is not a link to open.
        let reminder = r#"NOTICE: Make sure your Redirect URL is set to "http://127.0.0.1:53682/" in your custom config."#;
        assert_eq!(find_local_url(reminder), None);
    }

    // ---- writing the remote

    fn test_paths(dir: &Path) -> AppPaths {
        AppPaths::with_roots(&dir.join("config"), &dir.join("state"))
    }

    #[test]
    fn writes_a_private_rclone_conf_with_the_remote() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        write_remote(
            &paths,
            "gdrive",
            &client(),
            "{\"refresh_token\":\"1//fake\"}",
        )
        .unwrap();
        let text = fs::read_to_string(paths.rclone_conf()).unwrap();
        assert!(text.starts_with("[gdrive]\ntype = drive\n"));
        assert!(text.contains("scope = drive\n"));
        assert!(text.contains("token = {\"refresh_token\":\"1//fake\"}\n"));
        let mode = fs::metadata(paths.rclone_conf())
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn replaces_only_its_own_section() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        fs::create_dir_all(paths.config_dir()).unwrap();
        fs::write(
            paths.rclone_conf(),
            "# my notes\n[other]\ntype = local\n\n[gdrive]\ntype = drive\ntoken = OLD\n\n[last]\ntype = s3\n",
        )
        .unwrap();
        write_remote(&paths, "gdrive", &client(), "{\"refresh_token\":\"NEW\"}").unwrap();
        let text = fs::read_to_string(paths.rclone_conf()).unwrap();
        assert!(text.contains("# my notes\n[other]\ntype = local\n"));
        assert!(text.contains("[last]\ntype = s3\n"));
        assert!(text.contains("NEW") && !text.contains("OLD"));
        assert_eq!(text.matches("[gdrive]").count(), 1);
    }

    #[test]
    fn refuses_unsafe_names_and_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        assert!(write_remote(&paths, "a]\n[evil", &client(), "{}").is_err());
        assert!(write_remote(&paths, "ok", &client(), "{\n\"x\":1}").is_err());
        let mut bad = client();
        bad.client_secret = "line1\nline2".into();
        assert!(write_remote(&paths, "ok", &bad, "{}").is_err());
        assert!(
            !paths.rclone_conf().exists(),
            "nothing is written on refusal"
        );
    }

    // ---- driving a (fake) rclone

    fn fake_rclone(dir: &Path, script_body: &str) -> Rclone {
        let path: PathBuf = dir.join("rclone");
        fs::write(&path, format!("#!/bin/sh\n{script_body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        Rclone {
            binary: path,
            version: MIN_VERSION,
        }
    }

    fn authorize_retrying(
        rclone: &Rclone,
        options: &AuthorizeOptions,
        urls: &mut Vec<String>,
    ) -> Result<String> {
        crate::testutil::retry_while_text_file_busy(|| {
            authorize(rclone, &client(), options, &mut |url| {
                urls.push(url.to_string())
            })
        })
    }

    #[test]
    fn authorize_returns_the_token_hands_over_the_link_and_hides_the_secret_from_argv() {
        let dir = tempfile::tempdir().unwrap();
        // Records what the program was given, then behaves like rclone authorize.
        let script = format!(
            r#"echo "$@" > "$(dirname "$0")/argv.txt"
echo "$RCLONE_DRIVE_CLIENT_ID" > "$(dirname "$0")/env_id.txt"
echo 'NOTICE: Make sure your Redirect URL is set to "http://127.0.0.1:53682/" in your custom config.' >&2
echo "NOTICE: Please go to the following link: http://127.0.0.1:53682/auth?state=xyz" >&2
echo "NOTICE: Waiting for code..." >&2
printf '%s' '{TOKEN_OUTPUT}'"#
        );
        let rclone = fake_rclone(dir.path(), &script);
        let mut urls = Vec::new();
        let token = authorize_retrying(&rclone, &AuthorizeOptions::default(), &mut urls).unwrap();

        assert!(token.contains("1//fake"));
        assert_eq!(urls, vec!["http://127.0.0.1:53682/auth?state=xyz"]);
        let argv = fs::read_to_string(dir.path().join("argv.txt")).unwrap();
        assert!(argv.contains("authorize drive"), "{argv}");
        assert!(
            !argv.contains("GOCSPX") && !argv.contains("12345-abc"),
            "secret in argv: {argv}"
        );
        let env_id = fs::read_to_string(dir.path().join("env_id.txt")).unwrap();
        assert_eq!(env_id.trim(), "12345-abc.apps.googleusercontent.com");
    }

    #[test]
    fn authorize_gives_up_after_the_timeout() {
        let dir = tempfile::tempdir().unwrap();
        let rclone = fake_rclone(
            dir.path(),
            "echo 'NOTICE: Waiting for code...' >&2\nexec sleep 30",
        );
        let options = AuthorizeOptions {
            timeout: Duration::from_millis(400),
            ..AuthorizeOptions::default()
        };
        let started = Instant::now();
        let error = authorize_retrying(&rclone, &options, &mut Vec::new()).unwrap_err();
        assert!(error.to_string().contains("in time"), "{error}");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "the process must be killed"
        );
    }

    #[test]
    fn authorize_can_be_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let rclone = fake_rclone(dir.path(), "exec sleep 30");
        let options = AuthorizeOptions::default();
        options.cancel.store(true, Ordering::Relaxed);
        let error = authorize_retrying(&rclone, &options, &mut Vec::new()).unwrap_err();
        assert!(error.to_string().contains("cancelled"), "{error}");
    }

    #[test]
    fn authorize_reports_a_failing_rclone_without_leaking() {
        let dir = tempfile::tempdir().unwrap();
        let rclone = fake_rclone(
            dir.path(),
            "echo 'Failed: refresh_token=SECRETVALUE bad' >&2\nexit 1",
        );
        let error = authorize_retrying(&rclone, &AuthorizeOptions::default(), &mut Vec::new())
            .unwrap_err()
            .to_string();
        assert!(error.contains("could not complete"), "{error}");
        assert!(!error.contains("SECRETVALUE"), "{error}");
    }

    #[test]
    fn check_connection_translates_rclone_failures() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        let check = |body: &str| {
            let rclone = fake_rclone(dir.path(), body);
            crate::testutil::retry_while_text_file_busy(|| {
                check_connection(&rclone, &paths, "gdrive")
            })
            .unwrap()
        };
        assert_eq!(check("exit 0"), ConnectionStatus::Connected);
        assert_eq!(
            check(
                r#"echo 'couldn'"'"'t fetch token - maybe it has expired? ... "invalid_grant"' >&2; exit 1"#
            ),
            ConnectionStatus::TokenExpired
        );
        match check("echo 'oh no refresh_token=LEAK' >&2; exit 1") {
            ConnectionStatus::Failed(message) => assert!(!message.contains("LEAK"), "{message}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn lists_remotes_without_their_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::with_roots(&dir.path().join("c"), &dir.path().join("s"));
        assert!(list_remotes(&paths).is_empty());
        write_remote(&paths, "gdrive", &client(), "{\"refresh_token\":\"1//x\"}").unwrap();
        let text = std::fs::read_to_string(paths.rclone_conf()).unwrap();
        std::fs::write(
            paths.rclone_conf(),
            format!("{text}\n[fake]\ntype = local\n"),
        )
        .unwrap();
        let remotes = list_remotes(&paths);
        assert_eq!(
            remotes,
            [
                RemoteInfo {
                    name: "gdrive".into(),
                    kind: "drive".into()
                },
                RemoteInfo {
                    name: "fake".into(),
                    kind: "local".into()
                },
            ]
        );
        let json = serde_json::to_string(&remotes).unwrap();
        assert!(!json.contains("GOCSPX") && !json.contains("1//x"), "{json}");
    }

    #[test]
    fn reads_the_stored_client_back() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::with_roots(&dir.path().join("c"), &dir.path().join("s"));
        assert!(read_client(&paths, "gdrive").is_none());
        write_remote(&paths, "gdrive", &client(), "{\"refresh_token\":\"1//x\"}").unwrap();
        let back = read_client(&paths, "gdrive").unwrap();
        assert_eq!(back.client_id, client().client_id);
        assert_eq!(back.client_secret, client().client_secret);
        assert!(read_client(&paths, "other").is_none());
    }
}
