# grive drive

A Linux desktop application that automatically backs up a local folder to **Google Drive**. It does not reimplement the Drive API: it drives [rclone](https://rclone.org) and a systemd user timer, so backups keep running even when the application window is closed.

> **Status: early development.** There is no release yet. Milestones 0 (technical spikes), 1 (core library and `cloudsave-cli`), 2 (systemd scheduling) 3 (desktop shell: window, tray icon, autostart) and 4 (full interface: setup wizard, dashboard, exclusion tree, Drive folder browser, journal, settings) are finished; notifications and the `.deb` package are next. Browsing a real Drive and the full Google sign-in in the app still need a check with a real account.

Website: <https://grive.chez-miette.xyz> (the static pages live in [`site/`](site/)).

## What it is for

- Back up a folder (for example a data disk) to Google Drive on a daily or weekly schedule.
- Choose what to exclude with a folder tree and simple rules, instead of hand-editing rclone filter files.
- Show the backup state in the system tray, with notifications on errors.
- Never delete anything on Drive unless the user explicitly chooses the mirror mode.

Technology: Tauri 2, Vue 3 and TypeScript for the interface; a Rust core library and CLI for the backup logic; rclone for the transfers.

Target system: Linux Mint Debian Edition with Cinnamon first, other distributions on a best-effort basis.

## Google user data and privacy

The application asks you to sign in to your own Google account through the standard Google OAuth consent screen, using an OAuth client that **you** create in your own Google Cloud project. It reads and writes files in your Google Drive only to perform the backups you configure.

Read the full [Privacy Policy](https://grive.chez-miette.xyz/privacy.html).

The use and transfer to any other app of information received from Google APIs will adhere to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.

## Running it from the sources

```bash
npm install
npm run tauri dev        # the desktop app (window + tray icon), with live reload
cargo run -p cloudsave-cli -- status   # the command line
```

## Documentation

- [SPEC.md](SPEC.md): the product and architecture specification (in French).
- [docs/spikes.md](docs/spikes.md): results of the technical probes and what is still unverified against a real Drive account (in French).
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): code organisation, how a run works, and a Rust glossary.

## Contact and issues

Please use the [GitHub issues](https://github.com/hibol/griveDrive/issues) of this repository.

## License

Not chosen yet.
