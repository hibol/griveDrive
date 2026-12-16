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
- `src-tauri` and `src/` (later): the desktop app. It only configures and displays.

The backup never depends on the interface: closing the app does not stop it.

## Modules of `crates/core`

| Module | Role |
|---|---|
| `app` | The application name (one constant, so it can be renamed). |
| `paths` | Where files live (XDG folders). Tests inject a temporary folder. |
| `fsutil` | Atomic file writes (temporary file, then `rename`). |
| `error` | The library error type. |
| `jobs` | The job model (source, remote, mode, schedule, exclusions) and its validation. |
| `config` | Reading and writing `config.toml` (atomic, validated before saving). |
| `filters` | Generates the rclone filter file; escapes `* ? [ ] { } \`. |
| `rclone` | Finding rclone and its version (`locator`, `version`), building the command (`command`), reading its JSON log (`log`). |
| `outcome` | Turns rclone's exit code and log into a final state (`ok`, `warning`, `error`, `quota_deferred`...). |
| `status` | `status.json`: what the CLI writes and the app reads. |
| `lock` | One lock per job (no parallel runs) and one for `status.json`. |
| `runlog` | The log file of each run, and its rotation (30 days / 20 MB per job). |
| `network` | "Is the network reachable?" check. |
| `runner` | `run_job`: the whole sequence of one run. The only place that starts rclone. |
| `auth` | Google connection through `rclone authorize`; writes our own `rclone.conf`. |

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

### Files shared with the app

`status.json` is rewritten by several `cloudsave-cli` processes (one per running job).
Each update takes `status.lock`, reads the file, changes one job, writes atomically. A job
shown as `running` whose lock is no longer held (process killed, power cut) is read as
`interrupted`. `next_run` is not written by the CLI: the app fills it in from systemd.

### Tests

- Unit tests sit next to the code (`#[cfg(test)]`).
- `crates/core/tests/pipeline.rs` runs the real rclone against its **`local`** backend (a
  temporary folder plays Google Drive): exclusions, `.nobackup`, `copy` vs `sync`, safety
  checks, dry run, errors. No Google account is ever needed.
- `crates/cli/tests/cli.rs` starts the compiled `cloudsave-cli` and checks output and exit codes.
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
- **`#[cfg(test)]`**: code compiled only when running `cargo test`.
- **`Drop`**: when a value goes out of scope Rust runs its clean-up automatically. A job lock
  is released simply by letting the `JobLock` value go away.
