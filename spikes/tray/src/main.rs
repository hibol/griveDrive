// THROWAWAY spike. Goal: observe the tray icon under Cinnamon (StatusNotifier).
// Checks: icon shown, menu works, icon changes at runtime, tooltip, text of a
// menu item changes at runtime, closing the window hides it instead of quitting.

use std::{thread, time::Duration};
use tauri::{
    image::Image,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager, WindowEvent,
};

// Icons are embedded in the binary at compile time.
const ICONS: [(&str, &[u8]); 5] = [
    ("ok", include_bytes!("../icons/ok.png")),
    ("running", include_bytes!("../icons/running.png")),
    ("warning", include_bytes!("../icons/warning.png")),
    ("error", include_bytes!("../icons/error.png")),
    ("paused", include_bytes!("../icons/paused.png")),
];

fn main() {
    let result = tauri::Builder::default()
        .setup(|app| {
            // A menu item whose text we will update later (the "status line").
            let status = MenuItem::with_id(app, "status", "State: ok", false, None::<&str>)?;
            let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
            let pause = MenuItem::with_id(app, "pause", "Pause", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&status, &open, &pause, &quit])?;

            let first = Image::from_bytes(ICONS[0].1)?;
            let tray = TrayIconBuilder::with_id("main")
                .icon(first)
                .tooltip("spike-tray")
                .menu(&menu)
                .on_menu_event(|app, event| {
                    println!("[menu] clicked: {}", event.id.as_ref());
                    match event.id.as_ref() {
                        "open" => {
                            if let Some(window) = app.get_webview_window("main") {
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        }
                        "quit" => app.exit(0),
                        _ => {}
                    }
                })
                .on_tray_icon_event(|_tray, event| println!("[tray] event: {event:?}"))
                .build(app)?;

            // Every 3 seconds: change the icon, tooltip and status line.
            let status_item = status.clone();
            thread::spawn(move || {
                let mut index = 0;
                loop {
                    thread::sleep(Duration::from_secs(3));
                    index = (index + 1) % ICONS.len();
                    let (name, bytes) = ICONS[index];
                    if let Ok(image) = Image::from_bytes(bytes) {
                        let _ = tray.set_icon(Some(image));
                    }
                    let _ = tray.set_tooltip(Some(format!("spike-tray: {name}")));
                    let _ = status_item.set_text(format!("State: {name}"));
                    println!("[cycle] icon -> {name}");
                }
            });
            Ok(())
        })
        // Closing the window hides it; the app keeps living in the tray.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                println!("[window] close requested -> hide");
                let _ = window.hide();
                api.prevent_close();
            }
        })
        .run(tauri::generate_context!());

    if let Err(error) = result {
        eprintln!("tauri error: {error}");
    }
}
