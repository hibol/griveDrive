//! The desktop application: a window and a tray icon. It only displays what
//! `cloudsave-cli` writes and starts that program on request; a backup never
//! depends on this program running (CLAUDE.md, principle 1).

mod api_error;
mod commands;
mod snapshot;
mod state;
mod texts;
mod tray;
mod watcher;

use cloudsave_core::paths::AppPaths;
use tauri::{Manager, RunEvent};

use crate::state::{refresh, AppState};

/// Passed by the autostart entry: start in the tray without opening the window.
const HIDDEN_FLAG: &str = "--hidden";

fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_max_level(tracing::Level::INFO)
        .without_time()
        .init();

    let paths = match AppPaths::from_env() {
        Ok(paths) => paths,
        Err(error) => fail(&error.to_string()),
    };
    let app_path = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => fail(&format!("cannot find the path of this program: {error}")),
    };
    let start_hidden = std::env::args().any(|arg| arg == HIDDEN_FLAG);
    let watched_paths = paths.clone();

    let built = tauri::Builder::default()
        // Must come first. A second launch lands here, in the first process,
        // and then exits by itself.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // A second autostart (`--hidden`) must not pop the window up.
            if !args.iter().any(|arg| arg == HIDDEN_FLAG) {
                tray::show_main_window(app);
            }
        }))
        .manage(AppState::new(paths, app_path))
        .invoke_handler(tauri::generate_handler![
            commands::get_snapshot,
            commands::take_pending_view,
            commands::set_language,
            commands::set_autostart,
            commands::set_rclone_path,
            commands::get_rclone_settings,
            commands::get_job,
            commands::new_job,
            commands::save_job,
            commands::delete_job,
            commands::set_job_paused,
            commands::run_job_now,
            commands::stop_job,
            commands::preview_job,
            commands::job_command,
            commands::home_dir,
            commands::list_local_dirs,
            commands::list_source_dirs,
            commands::dir_size,
            commands::list_remote_dirs,
            commands::list_runs,
            commands::run_detail,
            commands::check_connection,
            commands::start_connect,
            commands::cancel_connect,
        ])
        .setup(move |app| {
            let handle = app.handle().clone();
            let first = app.state::<AppState>().builder.build();
            tray::create(&handle, &first)?;
            watcher::start(handle.clone(), &watched_paths)?;
            refresh(&handle);
            if !start_hidden {
                tray::show_main_window(&handle);
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    let app = match built {
        Ok(app) => app,
        Err(error) => fail(&format!("cannot start the application: {error}")),
    };

    app.run(|_app, event| {
        // Closing the window destroys it, which frees the memory of the web
        // view. Tauri would then exit because no window is left: we stay in
        // the tray instead. "Quit" asks for an exit with a code, which we let
        // through; "last window closed" comes without a code.
        if let RunEvent::ExitRequested {
            code: None, api, ..
        } = event
        {
            api.prevent_exit();
        }
    });
}

/// Print a message and leave with an error code.
fn fail(message: &str) -> ! {
    eprintln!("cloudsave: {message}");
    std::process::exit(1);
}
