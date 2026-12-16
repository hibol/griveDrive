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

More modules are listed here as milestones add them.

## Rust glossary (plain words)

- **Crate**: a Rust package. Here `cloudsave-core` is a library crate and
  `cloudsave-cli` a binary crate. Comparable to an npm package or a Maven module.
- **Workspace**: several crates built together from one root `Cargo.toml`
  (like npm workspaces or a Maven multi-module project).
- **`Result<T, E>`**: the return type of a function that can fail. It is either
  `Ok(value)` or `Err(error)`. There are no exceptions: the caller must look at
  the result. Our alias `Result<T>` fixes `E` to our own `Error`.
- **`?` operator**: written after a call that returns a `Result`. If it is an
  `Err`, the current function returns that error immediately; otherwise you get
  the value. It replaces the "try/catch and rethrow" you would write elsewhere.
- **`Option<T>`**: either `Some(value)` or `None`. Rust has no `null`.
- **`unwrap()`**: "give me the value or crash". Forbidden in our non-test code
  (enforced by a clippy rule); we handle the error instead.
- **Ownership**: every value has exactly one owner; when the owner goes out of
  scope the value is freed. Passing a value to a function *moves* it, unless you
  pass a reference.
- **Reference (`&T`)**: a read-only loan of a value, without taking ownership.
  `&mut T` is a loan that allows modification (only one at a time).
- **`String` vs `&str`**: `String` owns its text; `&str` borrows text that
  lives elsewhere. Same idea for `PathBuf` (owned) and `&Path` (borrowed).
- **`struct` / `enum`**: a `struct` is a record (like a class with only fields).
  An `enum` is a value that is exactly one of several variants, and each
  variant can carry data (like a sealed interface with implementations).
- **`impl`**: the block where methods of a struct or enum are written.
- **Trait**: a set of methods a type promises to provide, like an interface in
  Java or TypeScript. `Scheduler` will be one.
- **Derive (`#[derive(...)]`)**: asks the compiler to generate standard code,
  for example `Debug` (printing) or `Serialize` (turning into JSON/TOML).
- **`match`**: like `switch`, but the compiler checks that every case is covered.
- **Closure**: an anonymous function, written `|x| x + 1`.
- **`#[cfg(test)]`**: code compiled only when running `cargo test`.
