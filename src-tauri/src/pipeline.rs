use crate::capture;
use crate::error::{ErrorKind, SnapReadError, SnapResult};
use crate::history::HistoryItem;
use crate::ocr::engine::{OcrEngine, OcrRequest};
use crate::ocr::engines::tesseract::TesseractEngine;
use crate::ocr::lang::{missing_languages, validate_lang};
use crate::ocr::postprocess::format_ocr;
use crate::ocr::preprocess::{make_thumbnail_data_url, preprocess_file};
use crate::ocr::types::{OcrResult, PostProcessMode};
use crate::shortcut::ShortcutStatus;
use crate::state::{AppState, CancelToken, CapturePhase, CaptureSource, OcrSnapshot, StateEvent};
use crate::temp::CaptureTempDir;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

pub const EVENT_STATE: &str = "snapread://state";
pub const EVENT_RESULT: &str = "snapread://result";
pub const EVENT_ERROR: &str = "snapread://error";

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureOptions {
    pub lang: Option<String>,
    pub mode: Option<PostProcessMode>,
    #[serde(alias = "copy_to_clipboard")]
    pub copy_to_clipboard: Option<bool>,
    #[serde(alias = "hide_window")]
    pub hide_window: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueSeverity {
    Error,
    Warning,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvIssue {
    pub id: String,
    pub severity: IssueSeverity,
    pub title: String,
    pub detail: String,
    pub install_command: Option<String>,
    pub can_open_settings: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvironmentReport {
    pub os: String,
    pub session_type: String,
    pub desktop_env: String,
    pub tesseract_found: bool,
    pub tesseract_version: Option<String>,
    pub tesseract_path: Option<String>,
    pub installed_langs: Vec<String>,
    pub snipper_found: bool,
    pub snipper_name: Option<String>,
    pub screen_recording_granted: Option<bool>,
    pub shortcut_status: ShortcutStatus,
    pub issues: Vec<EnvIssue>,
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn next_result_id(timestamp_ms: u64) -> String {
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("ocr-{timestamp_ms}-{seq}")
}

fn emit_state(app: &AppHandle, phase: CapturePhase, source: CaptureSource) {
    let _ = app.emit(EVENT_STATE, StateEvent { phase, source });
}

pub async fn trigger_capture_from_ui_or_os(
    app: AppHandle,
    options: Option<CaptureOptions>,
    source: CaptureSource,
) -> SnapResult<OcrResult> {
    let opts = options.unwrap_or_default();
    let state = app.state::<AppState>();
    let settings = state.settings_snapshot();

    let lang = match opts.lang {
        Some(ref l) => validate_lang(l)?,
        None => validate_lang(&settings.lang)?,
    };
    let mode = opts.mode.unwrap_or(settings.default_mode);
    let copy_to_clipboard = opts.copy_to_clipboard.unwrap_or(settings.auto_copy);
    let hide_window = opts.hide_window.unwrap_or(settings.hide_on_capture);

    let guard = state.begin_capture().inspect_err(|err| {
        let _ = app.emit(EVENT_ERROR, err);
    })?;
    let cancel = guard.cancel.clone();

    let window = app.get_webview_window("main");
    let mut hid_window = false;
    if hide_window {
        if let Some(ref win) = window {
            if win.is_visible().unwrap_or(false) {
                let _ = win.hide();
                hid_window = true;
            }
        }
    }

    emit_state(&app, CapturePhase::Selecting, source);

    let app_for_blocking = app.clone();
    let join_res = tauri::async_runtime::spawn_blocking(move || {
        if hid_window {
            // Brief settle delay so the compositor removes our window before snipping starts.
            thread::sleep(Duration::from_millis(160));
        }

        let start = Instant::now();
        let temp = CaptureTempDir::new()?;
        let capture_path = temp.capture_png_path();

        capture::capture_region(&capture_path, &cancel)?;
        emit_state(&app_for_blocking, CapturePhase::Recognizing, source);

        let (snapshot, raw_result) = run_ocr_on_path(&capture_path, &lang, mode, start, &cancel)
            .map_err(|err| {
                if err.kind == ErrorKind::EmptyOcrResult
                    && capture::screen_recording_granted() == Some(false)
                {
                    return SnapReadError::permission_denied(
                        "No text was captured — Screen Recording permission may not be active for this build.",
                    )
                    .with_detail(
                        "In System Settings > Privacy & Security > Screen Recording, remove SnapRead (-), quit & reopen it, and re-enable access.",
                    );
                }
                err
            })?;
        Ok::<_, SnapReadError>((snapshot, raw_result))
    })
    .await;

    if hid_window {
        if let Some(ref win) = window {
            let _ = win.show();
            let _ = win.set_focus();
        }
    }

    let (snapshot, mut result) = match join_res {
        Ok(Ok(pair)) => pair,
        Ok(Err(err)) => {
            let phase = match err.kind {
                ErrorKind::Cancelled => CapturePhase::Cancelled,
                ErrorKind::EmptyOcrResult => CapturePhase::Empty,
                _ => CapturePhase::Error,
            };
            emit_state(&app, phase, source);
            let _ = app.emit(EVENT_ERROR, &err);
            return Err(err);
        }
        Err(join_err) => {
            let err = SnapReadError::internal(format!("Capture worker failed: {join_err}"));
            emit_state(&app, CapturePhase::Error, source);
            let _ = app.emit(EVENT_ERROR, &err);
            return Err(err);
        }
    };

    // Always store snapshot & history before clipboard attempt so text is never lost.
    if let Ok(mut last) = state.last_snapshot.lock() {
        *last = Some(snapshot);
    }

    let mut clipboard_error: Option<SnapReadError> = None;
    if copy_to_clipboard {
        match state.clipboard.set_text(&result.text) {
            Ok(()) => result.clipboard_copied = true,
            Err(err) => {
                result.clipboard_copied = false;
                clipboard_error = Some(err);
            }
        }
    }

    if settings.preserve_history {
        let item = HistoryItem {
            id: result.id.clone(),
            text: result.text.clone(),
            mode: result.mode,
            engine: result.engine.clone(),
            languages: result.languages.clone(),
            words: result.words,
            duration_ms: result.duration_ms,
            timestamp_ms: result.timestamp_ms,
        };
        if let Ok(mut hist) = state.history.lock() {
            hist.push(item, settings.history_limit);
        }
    }

    let _ = app.emit(EVENT_RESULT, &result);

    if let Some(cb_err) = clipboard_error {
        emit_state(&app, CapturePhase::Error, source);
        let _ = app.emit(EVENT_ERROR, &cb_err);
        return Err(cb_err);
    }

    emit_state(
        &app,
        if result.clipboard_copied {
            CapturePhase::Copied
        } else {
            CapturePhase::Idle
        },
        source,
    );
    Ok(result)
}

/// Runs preprocessing + OCR on an existing image path. Used by both GUI capture and CLI `--file`.
/// On macOS, prefers native offline Apple Vision (far better on dark-mode code, symbols & wide scripts)
/// and falls back cleanly to Tesseract if Vision fails.
pub fn run_ocr_on_path(
    path: &Path,
    lang: &str,
    mode: PostProcessMode,
    start: Instant,
    cancel: &CancelToken,
) -> SnapResult<(OcrSnapshot, OcrResult)> {
    #[cfg(target_os = "macos")]
    {
        use crate::ocr::engines::macos_vision::MacOsVisionEngine;
        use crate::ocr::preprocess::load_image_safe;

        if let Ok(decoded_image) = load_image_safe(path) {
            let orig_dims = [decoded_image.width(), decoded_image.height()];
            let vision = MacOsVisionEngine::new();
            match vision.recognize_file(path, orig_dims, lang, mode, cancel) {
                Ok(raw) => {
                    let text = format_ocr(&raw, mode);
                    if !text.trim().is_empty() {
                        let timestamp_ms = now_millis();
                        let duration_ms = start.elapsed().as_millis() as u64;
                        let id = next_result_id(timestamp_ms);
                        let thumbnail_data_url = make_thumbnail_data_url(&decoded_image, 160);
                        let snapshot = OcrSnapshot {
                            id,
                            raw,
                            duration_ms,
                            timestamp_ms,
                            thumbnail_data_url,
                        };
                        let result = snapshot.render(mode, false);
                        return Ok((snapshot, result));
                    }
                }
                Err(err) if err.kind == ErrorKind::Cancelled => return Err(err),
                Err(_) => {
                    // Fall through to Tesseract baseline if Apple Vision errors on this image/input.
                }
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        use crate::ocr::engines::windows_ocr::WindowsOcrEngine;
        use crate::ocr::preprocess::load_image_safe;

        if let Ok(decoded_image) = load_image_safe(path) {
            let win_ocr = WindowsOcrEngine::new();
            match win_ocr.recognize_file(path, &decoded_image, lang, cancel) {
                Ok(raw) => {
                    let text = format_ocr(&raw, mode);
                    if !text.trim().is_empty() {
                        let timestamp_ms = now_millis();
                        let duration_ms = start.elapsed().as_millis() as u64;
                        let id = next_result_id(timestamp_ms);
                        let thumbnail_data_url = make_thumbnail_data_url(&decoded_image, 160);
                        let snapshot = OcrSnapshot {
                            id,
                            raw,
                            duration_ms,
                            timestamp_ms,
                            thumbnail_data_url,
                        };
                        let result = snapshot.render(mode, false);
                        return Ok((snapshot, result));
                    }
                }
                Err(err) if err.kind == ErrorKind::Cancelled => return Err(err),
                Err(_) => {
                    // Fall through to Tesseract baseline if Windows OCR lacks the pack or fails.
                }
            }
        }
    }

    let (preprocessed, decoded_image) = preprocess_file(path)?;
    if preprocessed.is_blank {
        return Err(SnapReadError::empty_ocr_result());
    }

    let engine = TesseractEngine::new();
    let raw = engine.recognize(OcrRequest {
        image: &preprocessed,
        lang,
        psm_override: None,
        cancel,
    })?;

    let text = format_ocr(&raw, mode);
    if text.trim().is_empty() {
        return Err(SnapReadError::empty_ocr_result());
    }

    let timestamp_ms = now_millis();
    let duration_ms = start.elapsed().as_millis() as u64;
    let id = next_result_id(timestamp_ms);
    let thumbnail_data_url = make_thumbnail_data_url(&decoded_image, 160);

    let snapshot = OcrSnapshot {
        id,
        raw,
        duration_ms,
        timestamp_ms,
        thumbnail_data_url,
    };
    let result = snapshot.render(mode, false);
    Ok((snapshot, result))
}

/// Headless capture + OCR used by CLI `--capture`.
pub fn run_headless_capture(lang: &str, mode: PostProcessMode) -> SnapResult<OcrResult> {
    let start = Instant::now();
    let cancel = CancelToken::new();
    let temp = CaptureTempDir::new()?;
    let capture_path = temp.capture_png_path();
    capture::capture_region(&capture_path, &cancel)?;
    let (_snapshot, result) = run_ocr_on_path(&capture_path, lang, mode, start, &cancel)?;
    Ok(result)
}

/// Headless file OCR used by CLI `--file`.
pub fn run_headless_file(path: &Path, lang: &str, mode: PostProcessMode) -> SnapResult<OcrResult> {
    let start = Instant::now();
    let cancel = CancelToken::new();
    let (_snapshot, result) = run_ocr_on_path(path, lang, mode, start, &cancel)?;
    Ok(result)
}

/// Re-renders the last in-memory `OcrSnapshot` under a new post-processing mode.
pub fn reformat_last(state: &AppState, mode: PostProcessMode) -> Option<OcrResult> {
    let guard = state.last_snapshot.lock().ok()?;
    let snapshot = guard.as_ref()?;
    Some(snapshot.render(mode, false))
}

pub fn build_environment_report(
    active_lang: &str,
    shortcut_status: ShortcutStatus,
) -> EnvironmentReport {
    let engine = TesseractEngine::new();
    let bin_path = engine.binary_path();
    let tesseract_found = bin_path.is_some();
    let tesseract_version = if tesseract_found {
        engine.version()
    } else {
        None
    };
    let installed_langs = if tesseract_found {
        engine.list_languages().unwrap_or_default()
    } else {
        Vec::new()
    };

    let (snipper_found, snipper_name) = capture::snipper_info();
    let screen_recording_granted = capture::screen_recording_granted();
    let session_type = capture::session_type().to_string();
    let desktop_env = capture::desktop_env();

    #[cfg(target_os = "macos")]
    let native_langs = crate::ocr::engines::macos_vision::MacOsVisionEngine::supported_languages();
    #[cfg(target_os = "windows")]
    let native_langs = crate::ocr::engines::windows_ocr::WindowsOcrEngine::available_languages();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let native_langs: Vec<String> = Vec::new();
    let has_native_ocr = !native_langs.is_empty();

    let mut issues = Vec::new();

    if !tesseract_found && !has_native_ocr {
        issues.push(EnvIssue {
            id: "missing_tesseract".to_string(),
            severity: IssueSeverity::Error,
            title: "Tesseract OCR not found".to_string(),
            detail: "SnapRead needs Tesseract installed locally to recognize text.".to_string(),
            install_command: Some(TesseractEngine::install_hint()),
            can_open_settings: false,
        });
    } else if !has_native_ocr && !installed_langs.is_empty() {
        let missing = missing_languages(active_lang, &installed_langs);
        if !missing.is_empty() {
            issues.push(EnvIssue {
                id: "missing_lang".to_string(),
                severity: IssueSeverity::Error,
                title: format!("Missing language pack: {}", missing.join(", ")),
                detail: format!("Selected OCR language \"{active_lang}\" is not installed."),
                install_command: Some(TesseractEngine::lang_install_hint(&missing)),
                can_open_settings: false,
            });
        }
    }

    if !snipper_found {
        issues.push(EnvIssue {
            id: "missing_snipper".to_string(),
            severity: IssueSeverity::Error,
            title: "No region capture backend found".to_string(),
            detail: format!(
                "No supported screenshot selector was detected for {session_type} ({desktop_env})."
            ),
            install_command: capture::missing_snipper_hint(),
            can_open_settings: false,
        });
    }

    if screen_recording_granted == Some(false) {
        issues.push(EnvIssue {
            id: "macos_screen_recording".to_string(),
            severity: IssueSeverity::Error,
            title: "Screen Recording permission required".to_string(),
            detail:
                "Grant SnapRead Screen Recording access in System Settings and restart if needed."
                    .to_string(),
            install_command: None,
            can_open_settings: true,
        });
    }

    if shortcut_status.wayland_caveat {
        issues.push(EnvIssue {
            id: "wayland_shortcut_caveat".to_string(),
            severity: IssueSeverity::Warning,
            title: "Wayland global shortcut caveat".to_string(),
            detail: "Native Wayland compositors may block X11-style global hotkeys. Bind `snapread --capture` in your compositor config (Hyprland/Sway/KDE) for reliable activation."
                .to_string(),
            install_command: None,
            can_open_settings: false,
        });
    }

    if let Some(ref err) = shortcut_status.error {
        issues.push(EnvIssue {
            id: "shortcut_registration_failed".to_string(),
            severity: IssueSeverity::Warning,
            title: "Global shortcut unavailable".to_string(),
            detail: err.clone(),
            install_command: None,
            can_open_settings: false,
        });
    }

    EnvironmentReport {
        os: capture::os_name().to_string(),
        session_type,
        desktop_env,
        tesseract_found,
        tesseract_version,
        tesseract_path: bin_path.map(|p| p.display().to_string()),
        installed_langs,
        snipper_found,
        snipper_name,
        screen_recording_granted,
        shortcut_status,
        issues,
    }
}
