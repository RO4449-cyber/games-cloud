//! System tray (Windows) / menu bar extra (macOS). Closing the main window
//! hides it here so the app idles at minimal CPU/RAM while a game runs.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime, Wry};

pub const TRAY_ID: &str = "main-tray";

/// The greyed-out status line in the menu.
struct Status(MenuItem<Wry>);

pub fn set_status(app: &AppHandle, text: &str) {
    if let Some(s) = app.try_state::<Status>() {
        let _ = s.0.set_text(text);
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Games Cloud", true, None::<&str>)?;
    let sync = MenuItem::with_id(app, "sync_now", "Sync Now", true, None::<&str>)?;
    let status = MenuItem::with_id(app, "status", "Starting…", false, None::<&str>)?;
    app.manage(Status(status.clone()));
    let quit = MenuItem::with_id(app, "quit", "Quit Games Cloud", true, Some("CmdOrCtrl+Q"))?;
    let menu = Menu::with_items(
        app,
        &[&open, &PredefinedMenuItem::separator(app)?, &status, &sync, &PredefinedMenuItem::separator(app)?, &quit],
    )?;

    // macOS: monochrome template (MenuBarIconTemplate@2x) that adapts to light/dark menu bars.
    // Windows/Linux: the full-colour icon, since a black template would vanish on a dark taskbar.
    let bytes: &[u8] = if cfg!(target_os = "macos") { include_bytes!("../icons/tray.png") } else { include_bytes!("../icons/32x32.png") };
    let icon = tauri::image::Image::from_bytes(bytes)?;

    let builder = TrayIconBuilder::with_id(TRAY_ID);
    let builder = if cfg!(target_os = "macos") { builder.icon_templated(icon) } else { builder.icon(icon) };
    builder
        .tooltip("Games Cloud")
        .menu(&menu)
        // macOS convention: click opens the menu. Windows: left-click restores the window.
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main(app),
            "sync_now" => {
                let _ = app.emit("tray://sync-now", ());
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                if !cfg!(target_os = "macos") {
                    show_main(tray.app_handle());
                }
            }
        })
        .build(app)?;
    Ok(())
}

pub fn show_main<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn hide_main<R: Runtime>(app: &AppHandle<R>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    // Drop the Dock icon while living in the menu bar.
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}
