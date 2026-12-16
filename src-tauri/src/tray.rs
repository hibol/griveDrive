//! The system tray icon and its menu (SPEC.md §5.1).
//!
//! Limits found in the milestone 0 probe (docs/spikes.md): under Linux a click
//! on the icon itself sends no event, only the menu works; and the menu does
//! not widen for long texts.

use cloudsave_core::app::APP_DISPLAY_NAME;
use cloudsave_core::overview::IconKind;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, WebviewWindowBuilder, Wry};

use crate::snapshot::Snapshot;
use crate::state::AppState;
use crate::texts;

const ICON_OK: &[u8] = include_bytes!("../icons/tray-ok.png");
const ICON_RUNNING: &[u8] = include_bytes!("../icons/tray-running.png");
const ICON_WARNING: &[u8] = include_bytes!("../icons/tray-warning.png");
const ICON_ERROR: &[u8] = include_bytes!("../icons/tray-error.png");
const ICON_PAUSED: &[u8] = include_bytes!("../icons/tray-paused.png");

/// Handles kept so that the icon and the menu texts can be changed later.
pub struct Tray {
    icon: TrayIcon,
    status: MenuItem<Wry>,
    open: MenuItem<Wry>,
    backup: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

fn icon_image(kind: IconKind) -> tauri::Result<Image<'static>> {
    let bytes = match kind {
        IconKind::Ok => ICON_OK,
        IconKind::Running => ICON_RUNNING,
        IconKind::Warning => ICON_WARNING,
        IconKind::Error => ICON_ERROR,
        IconKind::Paused => ICON_PAUSED,
    };
    Image::from_bytes(bytes)
}

/// Label of the main window in `tauri.conf.json`.
const MAIN_WINDOW: &str = "main";

/// Show the main window, creating it if it does not exist.
///
/// The window is destroyed when closed (see `main.rs`) so that the web view
/// does not stay in memory while the application sits in the tray. Windows
/// are created on the main thread, whatever thread asks.
pub fn show_main_window(app: &AppHandle) {
    let handle = app.clone();
    if let Err(error) = app.run_on_main_thread(move || open_main_window(&handle)) {
        tracing::warn!("cannot open the window: {error}");
    }
}

fn open_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        for result in [window.show(), window.unminimize(), window.set_focus()] {
            if let Err(error) = result {
                tracing::warn!("cannot show the window: {error}");
            }
        }
        return;
    }
    let Some(config) = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == MAIN_WINDOW)
    else {
        tracing::warn!("no '{MAIN_WINDOW}' window in tauri.conf.json");
        return;
    };
    let created =
        WebviewWindowBuilder::from_config(app, config).and_then(|builder| builder.build());
    if let Err(error) = created {
        tracing::warn!("cannot create the window: {error}");
    }
}

/// Build the tray and keep its handles in the application state.
pub fn create(app: &AppHandle, snapshot: &Snapshot) -> tauri::Result<()> {
    let words = texts::menu_texts(snapshot.language);
    let status = MenuItem::with_id(
        app,
        "status",
        texts::status_line(snapshot),
        false,
        None::<&str>,
    )?;
    let open = MenuItem::with_id(app, "open", words.open, true, None::<&str>)?;
    let backup = MenuItem::with_id(app, "backup", words.backup_now, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", words.quit, true, None::<&str>)?;
    let line = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&status, &line, &open, &backup, &line, &quit])?;

    let icon = TrayIconBuilder::with_id("main")
        .icon(icon_image(snapshot.overview.icon)?)
        .tooltip(tooltip(snapshot))
        .menu(&menu)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main_window(app),
            "backup" => {
                let state = app.state::<AppState>();
                state.start_all_backups(&state.builder.build());
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;

    app.manage(Tray {
        icon,
        status,
        open,
        backup,
        quit,
    });
    Ok(())
}

fn tooltip(snapshot: &Snapshot) -> String {
    format!("{APP_DISPLAY_NAME} — {}", texts::status_line(snapshot))
}

/// Bring the icon, tooltip and menu in line with a new snapshot.
pub fn update(app: &AppHandle, snapshot: &Snapshot) {
    let Some(tray) = app.try_state::<Tray>() else {
        return; // not created yet (first refresh happens before)
    };
    let words = texts::menu_texts(snapshot.language);

    match icon_image(snapshot.overview.icon) {
        Ok(image) => {
            let _ = tray.icon.set_icon(Some(image));
        }
        Err(error) => tracing::warn!("cannot load the tray icon: {error}"),
    }
    let _ = tray.icon.set_tooltip(Some(tooltip(snapshot)));
    let _ = tray.status.set_text(texts::status_line(snapshot));
    let _ = tray.open.set_text(words.open);
    let _ = tray.backup.set_text(words.backup_now);
    let _ = tray.quit.set_text(words.quit);

    // "Back up now" makes no sense without any active job.
    let any_active = snapshot
        .overview
        .jobs
        .iter()
        .any(|j| j.enabled && !j.paused);
    let _ = tray.backup.set_enabled(any_active);
}
