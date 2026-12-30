use crate::state::{AppState, CaptureSource};
use std::sync::atomic::Ordering;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

pub const TRAY_ID: &str = "snapread-tray";
const MENU_CAPTURE: &str = "tray-capture";
const MENU_OPEN: &str = "tray-open";
const MENU_PAUSE: &str = "tray-pause";
const MENU_QUIT: &str = "tray-quit";

pub struct TrayMenuHandle {
    pub pause_item: MenuItem<tauri::Wry>,
}

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let paused = app.state::<AppState>().settings_snapshot().shortcut_paused;
    let capture_item = MenuItem::with_id(app, MENU_CAPTURE, "Capture region", true, None::<&str>)?;
    let open_item = MenuItem::with_id(app, MENU_OPEN, "Open SnapRead", true, None::<&str>)?;
    let pause_label = if paused {
        "Resume shortcut"
    } else {
        "Pause shortcut"
    };
    let pause_item = MenuItem::with_id(app, MENU_PAUSE, pause_label, true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, MENU_QUIT, "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&capture_item, &open_item, &pause_item, &sep, &quit_item],
    )?;
    app.manage(TrayMenuHandle { pause_item });

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("SnapRead")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            MENU_CAPTURE => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::pipeline::trigger_capture_from_ui_or_os(
                        handle,
                        None,
                        CaptureSource::Tray,
                    )
                    .await;
                });
            }
            MENU_OPEN => show_main_window(app),
            MENU_PAUSE => {
                let next_paused = !app.state::<AppState>().settings_snapshot().shortcut_paused;
                let _ = crate::shortcut::set_paused(app, next_paused);
            }
            MENU_QUIT => {
                app.state::<AppState>()
                    .is_quitting
                    .store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let _tray = builder.build(app)?;
    Ok(())
}

pub fn update_pause_item_label(app: &AppHandle, paused: bool) {
    if let Some(tray_handle) = app.try_state::<TrayMenuHandle>() {
        let label = if paused {
            "Resume shortcut"
        } else {
            "Pause shortcut"
        };
        let _ = tray_handle.pause_item.set_text(label);
    }
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
