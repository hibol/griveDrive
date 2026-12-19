# Architecture

This document explains how the code is organised and, because the maintainer
knows Vue/TypeScript/Java/Python but not Rust, what the Rust notions used in
the code mean. `SPEC.md` remains the source of truth for what the product does.

## Big picture

```
systemd --user timer ──▶ cloudsave-cli run <job> ──▶ rclone ──▶ Google Drive
                              │
                              ▼ writes
                  config.toml / status.json / logs      ◀── read by the Tauri app
```

- `crates/core` (library): all the backup logic. No user interface.
- `crates/cli` (binary `cloudsave-cli`): thin command-line wrapper around `core`.
- `src-tauri` (binary `cloudsave`) and `src/` (Vue): the desktop app. It displays what the CLI wrote and starts the CLI on request.

The backup never depends on the interface: closing the app does not stop it.

## Modules of `crates/core`

| Module | Role |
|---|---|
| `app` | The application name, display name and CLI file name (constants, so a rename is a one-line change). |
| `paths` | Where files live (XDG folders). Tests inject a temporary folder. |
| `fsutil` | Atomic file writes (temporary file, then `rename`). |
| `error` | The library error type. |
| `jobs` | The job model (source, remote, mode, schedule, exclusions) and its validation. |
| `config` | Reading and writing `config.toml` (atomic, validated before saving), including the interface language (`en` by default, `fr`). |
| `filters` | Generates the rclone filter file; escapes `* ? [ ] { } \`. |
| `rclone` | Finding rclone and its version (`locator`, `version`), building the command (`command`), reading its JSON log (`log`). |
| `outcome` | Turns rclone's exit code and log into a final state (`ok`, `warning`, `error`, `quota_deferred`...). |
| `status` | `status.json`: what the CLI writes and the app reads. |
| `lock` | One lock per job (no parallel runs) and one for `status.json`. While a run is alive, its lock file also holds the process number of rclone. |
| `stop` | Stops a running backup: reads that number (only from a held lock) and sends rclone SIGTERM. The CLI then records `interrupted` itself. Pausing a job does *not* stop a run in progress. |
| `runlog` | The log file of each run, and its rotation (30 days / 20 MB per job). |
| `network` | "Is the network reachable?" check. |
| `runner` | `run_job`: the whole sequence of one run. The only place that starts rclone. |
| `auth` | Google connection through `rclone authorize`; writes our own `rclone.conf`. |
| `overview` | What the app shows: every job's state plus one summary (`IconKind`) for the tray icon. Pure data, no I/O. |
| `autostart` | The `~/.config/autostart/cloudsave.desktop` entry (starts the app hidden at login). Marker line: a foreign file is never touched. |
| `launcher` | Starts `cloudsave-cli run <job>` in the background for "Back up now". |
| `manage` | Create, edit, delete and pause jobs: saves `config.toml` first, then asks the scheduler to install the timer. A refused timer does not undo the save (`SavedJob.schedule_error`). |
| `browse` | Folder lists for the window: local folders (with the ones we skip on our own, `.nobackup` and the like), Drive folders (`rclone lsjson --dirs-only`) and a size estimate. Paths typed by the person are checked (no `..`). |
| `preview` | Dry run for the editor: "what would be copied?" without writing anything. |
| `journal` | Reads past run logs back into a list and a per-run detail (files in trouble, messages). |
| `setup` | Reports the rclone installation (found, too old, missing) for the wizard and settings. |
| `scheduler` | The `Scheduler` trait and `SystemdScheduler`: generates `cloudsave-<id>.service` / `.timer` (`units`), drives `systemctl --user` (`systemd`). |

### What happens in `cloudsave-cli run <job>`

`runner::run_job` does, in this order (SPEC.md §4.5):

1. Take the job lock. Already taken: leave quietly, nothing is written.
2. Job disabled or paused: stop (a paused job is recorded as `paused`).
3. Safety checks, all before rclone starts. Any failure records `error` and stops:
   - the source exists, is a folder, is readable and **is not empty** (an empty folder
     is the typical sign of an unmounted disk; with `sync` it would wipe the remote);
   - rclone is found and recent enough;
   - the network answers (skipped for a `local` remote). No network is `offline`, not an error.
4. Regenerate the filter file from the configuration.
5. Write `running` in `status.json`.
6. Start rclone with an argument list (no shell). Read its JSON log from stderr line by
   line: copy it to our log file (secrets masked), update progress, collect errors.
7. Translate exit code + log into a final state and write it.

### How the timer ties in

`cloudsave-cli schedule apply` (and later the app) calls `Scheduler::apply_all(config)`:
for every enabled job it writes the two unit files, runs `daemon-reload` if something
changed, `enable --now` the timer, and `restart`s it when its schedule changed. Timers of
jobs no longer in `config.toml` are removed. Only files starting with the line
`# Generated by cloudsave` are ever overwritten or deleted: the same folder holds other
programs' units. The service just runs `cloudsave-cli run <id>`; every decision stays in
the CLI and `config.toml`. `systemctl` is behind a trait (`Systemctl`) so unit tests use a
fake one; `crates/core/tests/systemd_real.rs` (ignored by default) checks the real thing.

### Files shared with the app

`status.json` is rewritten by several `cloudsave-cli` processes (one per running job).
Each update takes `status.lock`, reads the file, changes one job, writes atomically. A job
shown as `running` whose lock is no longer held (process killed, power cut) is read as
`interrupted`. `next_run` is not written by the CLI: the app fills it in from systemd.

## The desktop app (`src-tauri` + `src/`)

The app keeps **no state of its own**: everything it shows is rebuilt from
`config.toml`, `status.json`, the autostart entry and the scheduler. It can be closed and
reopened at any time without losing anything, and a backup never needs it.

```
 config.toml ─┐
 status.json ─┼─▶ SnapshotBuilder ─▶ Snapshot ─┬─▶ tray icon + menu (tray.rs, texts.rs)
 autostart   ─┤   (snapshot.rs)                └─▶ window, event "snapshot-changed"
 systemd     ─┘
        ▲
        └── watcher.rs: notices a change in status.json / config.toml (inotify),
            and looks again every 10 s (a dead run is only visible through its lock)
```

| File | Role |
|---|---|
| `main.rs` | Builds the app: single-instance plugin, commands, tray, watcher. Keeps the app alive when the last window closes. `--hidden` starts without a window (used by autostart). |
| `snapshot.rs` | `Snapshot` (what the window and tray need) and the builder. Next run times are asked to systemd at most once a minute. |
| `state.rs` | `AppState` and `refresh()`: re-read everything; if something changed, update the tray and emit the event. |
| `tray.rs` / `texts.rs` | The tray icon, its menu, and its short texts in English/French (the tray is native, so it cannot use `vue-i18n`). |
| `watcher.rs` | File watching with the `notify` crate. |
| `commands.rs` | Every function the window can call (listed by topic below). Slow ones are `async` and run on a worker thread. |
| `api_error.rs` | The error shape sent to the window: a stable `code` (translated by the window as `errors.<code>`) plus the raw message. |

Commands by topic:

- **View**: `get_snapshot`, `take_pending_view` (the tray can ask for "Journal" before the window exists).
- **Settings**: `set_language`, `set_autostart`, `set_rclone_path`, `get_rclone_settings`.
- **Jobs**: `get_job`, `new_job`, `save_job`, `delete_job`, `set_job_paused`, `run_job_now`, `stop_job`.
- **Editor**: `preview_job`, `job_command`, `home_dir`, `list_local_dirs`, `list_source_dirs`, `dir_size`, `list_remote_dirs`.
- **Journal**: `list_runs`, `run_detail`.
- **Google**: `check_connection`, `start_connect`, `cancel_connect`. The sign-in runs in a thread and reports with the events `connect-url` and `connect-finished`; the app opens the browser itself (`xdg-open`, local addresses only). The client secret travels from the form to Rust and is never sent back.

Frontend (`src/`): `api.ts` is the only file that calls Rust (`invoke`); `types.ts` mirrors
the Rust data by hand; `store.ts` holds the shared snapshot; `nav.ts` is a tiny router
(no `vue-router`: five screens); texts are in `locales/en.json` and `locales/fr.json`
(English default, no detection of the system language).

| Screen | What it does |
|---|---|
| `Dashboard.vue` | One card per job (`JobCard.vue`): state, last/next run, "Back up now", pause. |
| `Wizard.vue` | Six steps for the first job: rclone, Google account, where, exclusions, schedule, summary. |
| `JobEditor.vue` | The same fields on one page, plus the preview and the exact command. |
| `Journal.vue` | List of runs and the detail of the selected one. |
| `Settings.vue` | Language, autostart, Google reconnect, rclone path. |

Exclusion tree (`components/ExclusionTree.vue`, rules in `exclusions.ts`): folders load one
level at a time; a folder is *included*, *excluded*, *inherited* (a parent is excluded: it
cannot be re-included, we only exclude, never include) or *partial* (some descendants are
excluded). Excluding a folder drops the now-redundant rules below it. `exclusions.test.ts`
runs with `npm test` (Node's built-in test runner, no extra dependency).

The window is **destroyed** when closed and created again when asked (tray "Open", second
launch). Hiding it kept the web view in memory (~130 MB measured), which is a bad deal for a
program that sits in the tray all day. `custom-protocol` is the Cargo feature that makes the
program use the embedded `dist/` instead of the dev server; `npm run tauri build` sets it.

### Tests

- Unit tests sit next to the code (`#[cfg(test)]`).
- `crates/core/tests/pipeline.rs` runs the real rclone against its **`local`** backend (a
  temporary folder plays Google Drive): exclusions, `.nobackup`, `copy` vs `sync`, safety
  checks, dry run, errors. No Google account is ever needed.
- `crates/cli/tests/cli.rs` starts the compiled `cloudsave-cli` and checks output and exit codes.
- `crates/core/tests/systemd_real.rs` is **ignored by default**: it creates a short-lived timer in `~/.config/systemd/user` to check the real systemd. Run it with `cargo test -p cloudsave-core --test systemd_real -- --ignored --nocapture`.
- Lines that cannot be produced without a real Drive (upload limit, revoked token) are
  fabricated in tests and listed as unverified in `docs/spikes.md`.

## Rust glossary (plain words)

- **Crate**: a Rust package. Here `cloudsave-core` is a library crate and
  `cloudsave-cli` a binary crate. Comparable to an npm package or a Maven module.
- **Workspace**: several crates built together from one root `Cargo.toml`
  (like npm workspaces or a Maven multi-module project).
- **Module (`mod`)**: a namespace, usually one file. Things are private unless
  marked `pub`.
- **`Result<T, E>`**: the return type of a function that can fail. It is either
  `Ok(value)` or `Err(error)`. There are no exceptions: the caller must look at
  the result. Our alias `Result<T>` fixes `E` to our own `Error`.
- **`?` operator**: written after a call that returns a `Result`. If it is an
  `Err`, the current function returns that error immediately; otherwise you get
  the value. It replaces the "try/catch and rethrow" you would write elsewhere.
- **`Option<T>`**: either `Some(value)` or `None`. Rust has no `null`.
- **`let Some(x) = ... else { return ... };`**: take the value out of an `Option`,
  or leave the function right away.
- **`unwrap()`**: "give me the value or crash". Forbidden in our non-test code
  (enforced by a clippy rule); we handle the error instead.
- **Ownership**: every value has exactly one owner; when the owner goes out of
  scope the value is freed. Passing a value to a function *moves* it, unless you
  pass a reference.
- **Reference (`&T`)**: a read-only loan of a value, without taking ownership.
  `&mut T` is a loan that allows modification (only one at a time).
- **Lifetime (`'a`)**: a label the compiler uses to check that a reference never
  outlives what it points to. `StatusStore<'a>` holds `&'a AppPaths`: it cannot
  outlive the paths it borrows.
- **`String` vs `&str`**: `String` owns its text; `&str` borrows text that
  lives elsewhere. Same idea for `PathBuf` (owned) and `&Path` (borrowed).
- **`struct` / `enum`**: a `struct` is a record (like a class with only fields).
  An `enum` is a value that is exactly one of several variants, and each
  variant can carry data (like a sealed interface with implementations).
- **`impl`**: the block where methods of a struct or enum are written.
- **Trait**: a set of methods a type promises to provide, like an interface in
  Java or TypeScript. `RcloneLocator`, `NetworkCheck` and `OAuthClientProvider` are traits.
- **`&dyn Trait`**: "a reference to anything that implements this trait". It is how
  the runner accepts either the real network check or a fake one in tests.
- **`impl Fn(...)` / closure**: an anonymous function, written `|x| x + 1`. A parameter
  typed `impl FnOnce(&mut JobStatus)` receives such a function (like a callback).
- **Derive (`#[derive(...)]`)**: asks the compiler to generate standard code,
  for example `Debug` (printing), `Clone` (copying) or `Serialize` (turning into JSON/TOML).
- **`serde`**: the library that converts structs to and from JSON/TOML using those derives.
- **`match`**: like `switch`, but the compiler checks that every case is covered.
- **Thread**: a parallel flow of execution in one process. `std::thread::spawn` starts one;
  `mpsc` channels let threads send messages to each other.
- **`Arc<AtomicBool>`**: a true/false flag that several threads can share and change safely
  (used for the "Cancel" button of the Google connection).
- **`Box<dyn Trait>`**: an owned value of "some type implementing the trait", chosen at run
  time. `SystemdScheduler` holds a `Box<dyn Systemctl>`: the real command in production, a
  recording fake in tests.
- **`#[cfg(test)]`**: code compiled only when running `cargo test`.
- **`Drop`**: when a value goes out of scope Rust runs its clean-up automatically. A job lock
  is released simply by letting the `JobLock` value go away.
- **Tauri command (`#[tauri::command]`)**: a Rust function the Vue code can call with
  `invoke("name", args)`. It returns a value (or an error text) as a promise. Think of it as
  a tiny REST endpoint inside the program.
- **Tauri event**: a message from Rust to the window (`app.emit("name", data)`), received in
  Vue with `listen("name", handler)`. Used to push a new `Snapshot` when something changed.
- **`async` command and `spawn_blocking`**: a plain Tauri command runs on the thread that
  draws the window, so a slow one (listing Drive, measuring a folder) would freeze it. An
  `async` command runs elsewhere; the actual blocking work is handed to a worker thread
  with `spawn_blocking` (our helper is called `blocking`). In Vue terms: do not `await`
  heavy work on the UI thread.
- **`State<T>` / `manage`**: shared data registered once in the Tauri builder and handed to
  every command that asks for it (like a singleton injected by the framework).
- **`Mutex<T>`**: a box that only one thread can open at a time. `lock()` gives access; a
  "poisoned" mutex means a thread crashed while holding it, and `unwrap_or_else(|e| e.into_inner())`
  takes the data anyway.
- **`Send` / `Sync`**: markers the compiler uses to know a value may be moved to, or shared
  with, another thread. A `Box<dyn Systemctl>` has neither, which is why the app builds its
  scheduler on demand instead of storing it.
- **Feature (Cargo)**: a compile-time switch declared in `Cargo.toml` (`custom-protocol`).
