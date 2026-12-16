//! Developer tool for the guided manual test: connect a Google account and
//! create the remote in our dedicated `rclone.conf`. Not shipped; the desktop
//! app will do the same through `cloudsave_core::auth`.
//!
//! ```text
//! cargo run -p cloudsave-core --example connect -- <client_secret_*.json> [remote-name]
//! ```
//!
//! The JSON file is the one downloaded from the Google Cloud console. Its
//! content is never printed.

use std::process::Command;

use cloudsave_core::auth::{
    authorize, check_connection, write_remote, AuthorizeOptions, ConnectionStatus, OAuthClient,
};
use cloudsave_core::paths::AppPaths;
use cloudsave_core::rclone::{PathLocator, Rclone};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let file = args
        .next()
        .ok_or("usage: connect <client_secret_*.json> [remote-name]")?;
    let remote = args.next().unwrap_or_else(|| "gdrive".to_string());

    let client = OAuthClient::from_google_json(&std::fs::read_to_string(&file)?)?;
    let paths = AppPaths::from_env()?;
    let rclone = Rclone::detect(&PathLocator::from_env(None))?;
    println!("rclone {} found", rclone.version);

    let mut open_link = |url: &str| {
        println!("Opening your browser. If nothing happens, open this link:\n  {url}");
        // The link is one argument: no shell is involved.
        let _ = Command::new("xdg-open").arg(url).status();
    };
    let token = authorize(
        &rclone,
        &client,
        &AuthorizeOptions::default(),
        &mut open_link,
    )?;
    write_remote(&paths, &remote, &client, &token)?;
    println!(
        "Remote '{remote}' written to {}",
        paths.rclone_conf().display()
    );

    match check_connection(&rclone, &paths, &remote)? {
        ConnectionStatus::Connected => println!("Connection to Google Drive works."),
        ConnectionStatus::TokenExpired => println!("The token was rejected: connect again."),
        ConnectionStatus::Failed(message) => println!("Connection check failed: {message}"),
    }
    Ok(())
}
