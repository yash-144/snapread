use crate::error::{SnapReadError, SnapResult};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

pub const EVENT_SHORTCUT: &str = "snapread://shortcut";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShortcutStatus {
    pub shortcut: String,
    pub registered: bool,
    pub error: Option<String>,
    pub wayland_caveat: bool,
}

pub fn default_shortcut() -> &'static str {
    "CommandOrControl+Shift+X"
}

pub fn is_wayland_session() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::capture::linux::detect_session_type() == crate::capture::linux::SessionType::Wayland
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

pub fn parse_shortcut(spec: &str) -> SnapResult<Shortcut> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(SnapReadError::shortcut_invalid("Shortcut cannot be empty."));
    }
    trimmed.parse::<Shortcut>().map_err(|err| {
        SnapReadError::shortcut_invalid(format!("Invalid shortcut \"{trimmed}\"."))
            .with_detail(err.to_string())
    })
}

pub fn register_initial_shortcut(app: &AppHandle) -> ShortcutStatus {
    let state = app.state::<AppState>();
    let settings = state.settings_snapshot();
    let wayland_caveat = is_wayland_session();

    if settings.shortcut_paused {
        let status = ShortcutStatus {
            shortcut: settings.shortcut,
            registered: false,
            error: None,
            wayland_caveat,
        };
        state.set_shortcut_status(status.clone());
        let _ = app.emit(EVENT_SHORTCUT, &status);
        return status;
    }

    let status = match register_binding(app, &settings.shortcut) {
        Ok(()) => ShortcutStatus {
            shortcut: settings.shortcut,
            registered: true,
            error: None,
            wayland_caveat,
        },
        Err(err) => ShortcutStatus {
            shortcut: settings.shortcut,
            registered: false,
            error: Some(err.message),
            wayland_caveat,
        },
    };
    state.set_shortcut_status(status.clone());
    let _ = app.emit(EVENT_SHORTCUT, &status);
    status
}

/// Atomically rebinds the global shortcut, rolling back to `old_shortcut` on failure.
pub fn rebind_shortcut(
    app: &AppHandle,
    old_shortcut: &str,
    old_paused: bool,
    new_shortcut: &str,
    new_paused: bool,
) -> SnapResult<ShortcutStatus> {
    let wayland_caveat = is_wayland_session();
    let state = app.state::<AppState>();

    // Validate target syntax before unregistering anything.
    let _ = parse_shortcut(new_shortcut)?;

    if new_paused {
        let _ = app.global_shortcut().unregister_all();
        let status = ShortcutStatus {
            shortcut: new_shortcut.to_string(),
            registered: false,
            error: None,
            wayland_caveat,
        };
        state.set_shortcut_status(status.clone());
        let _ = app.emit(EVENT_SHORTCUT, &status);
        return Ok(status);
    }

    // If unchanged and already registered, avoid needless churn.
    if !old_paused && old_shortcut == new_shortcut && state.shortcut_status_snapshot().registered {
        return Ok(state.shortcut_status_snapshot());
    }

    let _ = app.global_shortcut().unregister_all();
    match register_binding(app, new_shortcut) {
        Ok(()) => {
            let status = ShortcutStatus {
                shortcut: new_shortcut.to_string(),
                registered: true,
                error: None,
                wayland_caveat,
            };
            state.set_shortcut_status(status.clone());
            let _ = app.emit(EVENT_SHORTCUT, &status);
            Ok(status)
        }
        Err(err) => {
            // Roll back previous active binding if it was enabled.
            if !old_paused {
                let _ = register_binding(app, old_shortcut);
            }
            let status = ShortcutStatus {
                shortcut: old_shortcut.to_string(),
                registered: !old_paused && is_shortcut_active(app, old_shortcut),
                error: Some(err.message.clone()),
                wayland_caveat,
            };
            state.set_shortcut_status(status.clone());
            let _ = app.emit(EVENT_SHORTCUT, &status);
            Err(err)
        }
    }
}

pub fn set_paused(app: &AppHandle, paused: bool) -> SnapResult<ShortcutStatus> {
    let state = app.state::<AppState>();
    let current = state.settings_snapshot();
    let status = rebind_shortcut(
        app,
        &current.shortcut,
        current.shortcut_paused,
        &current.shortcut,
        paused,
    )?;

    if let Ok(mut settings) = state.settings.write() {
        settings.shortcut_paused = paused;
        if let Some(path) = crate::settings::default_config_path() {
            let _ = crate::settings::save_settings(&path, &settings);
        }
    }
    crate::tray::update_pause_item_label(app, paused);
    Ok(status)
}

fn is_shortcut_active(app: &AppHandle, spec: &str) -> bool {
    parse_shortcut(spec)
        .map(|sc| app.global_shortcut().is_registered(sc))
        .unwrap_or(false)
}

fn register_binding(app: &AppHandle, spec: &str) -> SnapResult<()> {
    let shortcut = parse_shortcut(spec)?;
    let handle = app.clone();
    app.global_shortcut()
        .on_shortcut(shortcut, move |_app, _sc, event| {
            if event.state() == ShortcutState::Pressed {
                let app_for_task = handle.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = crate::pipeline::trigger_capture_from_ui_or_os(
                        app_for_task,
                        None,
                        crate::state::CaptureSource::Hotkey,
                    )
                    .await;
                });
            }
        })
        .map_err(|err| {
            SnapReadError::shortcut_conflict(format!(
                "Could not register shortcut \"{spec}\"; it may already be in use."
            ))
            .with_detail(err.to_string())
        })
}
