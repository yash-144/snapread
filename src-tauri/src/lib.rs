pub mod capture;
pub mod cli;
pub mod clipboard;
pub mod error;
pub mod history;
pub mod ocr;
pub mod pipeline;
pub mod settings;
pub mod shortcut;
pub mod state;
pub mod temp;
pub mod tray;

use error::SnapResult;
use history::HistoryItem;
use ocr::engine::OcrEngine;
use ocr::engines::tesseract::TesseractEngine;
use ocr::types::{OcrResult, PostProcessMode};
use pipeline::{CaptureOptions, EnvironmentReport};
use settings::{AppSettings, PartialAppSettings};
use shortcut::ShortcutStatus;
use state::{AppState, CaptureSource};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};

#[tauri::command]
async fn capture_and_ocr(app: AppHandle, options: Option<CaptureOptions>) -> SnapResult<OcrResult> {
    pipeline::trigger_capture_from_ui_or_os(app, options, CaptureSource::Button).await
}

#[tauri::command]
async fn capture_screen_text(app: AppHandle) -> SnapResult<String> {
    let result = pipeline::trigger_capture_from_ui_or_os(app, None, CaptureSource::Button).await?;
    Ok(result.text)
}

#[tauri::command]
fn cancel_capture(state: State<'_, AppState>) -> bool {
    state.cancel_active()
}

#[tauri::command]
fn reformat_last_ocr(state: State<'_, AppState>, mode: PostProcessMode) -> Option<OcrResult> {
    pipeline::reformat_last(&state, mode)
}

#[tauri::command]
fn copy_text(state: State<'_, AppState>, text: String) -> SnapResult<()> {
    state.clipboard.set_text(&text)
}

#[tauri::command]
fn default_shortcut() -> &'static str {
    shortcut::default_shortcut()
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state
        .settings_snapshot()
        .with_shortcut_status(state.shortcut_status_snapshot())
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: PartialAppSettings,
) -> SnapResult<AppSettings> {
    let current = state.settings_snapshot();
    let next = settings.apply_to(&current)?;

    let shortcut_changed =
        next.shortcut != current.shortcut || next.shortcut_paused != current.shortcut_paused;
    let status = if shortcut_changed {
        shortcut::rebind_shortcut(
            &app,
            &current.shortcut,
            current.shortcut_paused,
            &next.shortcut,
            next.shortcut_paused,
        )?
    } else {
        state.shortcut_status_snapshot()
    };

    if let Ok(mut guard) = state.settings.write() {
        *guard = next.clone();
    }
    if let Ok(mut hist) = state.history.lock() {
        if !next.preserve_history {
            hist.clear();
        } else {
            hist.apply_limit(next.history_limit);
        }
    }
    if let Some(path) = settings::default_config_path() {
        settings::save_settings(&path, &next)?;
    }
    if shortcut_changed {
        tray::update_pause_item_label(&app, next.shortcut_paused);
    }

    Ok(next.with_shortcut_status(status))
}

#[tauri::command]
fn set_shortcut_paused(app: AppHandle, paused: bool) -> SnapResult<ShortcutStatus> {
    shortcut::set_paused(&app, paused)
}

#[tauri::command]
fn check_environment(state: State<'_, AppState>) -> EnvironmentReport {
    let active_lang = state.settings_snapshot().lang;
    let status = state.shortcut_status_snapshot();
    pipeline::build_environment_report(&active_lang, status)
}

#[tauri::command]
fn list_ocr_languages() -> SnapResult<Vec<String>> {
    TesseractEngine::new().list_languages()
}

#[tauri::command]
fn get_history(state: State<'_, AppState>) -> Vec<HistoryItem> {
    state.history.lock().map(|h| h.list()).unwrap_or_default()
}

#[tauri::command]
fn delete_history_item(state: State<'_, AppState>, id: String) {
    if let Ok(mut h) = state.history.lock() {
        h.delete(&id);
    }
}

#[tauri::command]
fn clear_history(state: State<'_, AppState>) {
    if let Ok(mut h) = state.history.lock() {
        h.clear();
    }
}

#[tauri::command]
fn open_permission_settings() -> SnapResult<()> {
    capture::open_permission_settings()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let start_hidden = cli::should_start_hidden();
    let initial_settings = settings::load_settings(settings::default_config_path().as_deref());
    let wayland_caveat = shortcut::is_wayland_session();

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            tray::show_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState::new(initial_settings, wayland_caveat))
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let state = app.state::<AppState>();
                if !state.is_quitting.load(Ordering::SeqCst)
                    && state.settings_snapshot().close_to_tray
                {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .setup(move |app| {
            let handle = app.handle();
            if let Err(err) = tray::setup_tray(handle) {
                log::warn!("Tray icon setup failed: {err}");
            }
            let _ = shortcut::register_initial_shortcut(handle);

            if start_hidden {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            capture_and_ocr,
            capture_screen_text,
            cancel_capture,
            reformat_last_ocr,
            copy_text,
            default_shortcut,
            get_settings,
            update_settings,
            set_shortcut_paused,
            check_environment,
            list_ocr_languages,
            get_history,
            delete_history_item,
            clear_history,
            open_permission_settings,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            let state = app_handle.state::<AppState>();
            if !state.is_quitting.load(Ordering::SeqCst) && state.settings_snapshot().close_to_tray
            {
                api.prevent_exit();
            }
        }
    });
}
