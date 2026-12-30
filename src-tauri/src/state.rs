use crate::clipboard::ClipboardHolder;
use crate::error::{SnapReadError, SnapResult};
use crate::history::HistoryStore;
use crate::ocr::types::{OcrResult, PostProcessMode, RawOcrOutput};
use crate::settings::AppSettings;
use crate::shortcut::ShortcutStatus;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

#[derive(Debug, Clone, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapturePhase {
    Idle,
    Selecting,
    Recognizing,
    Copied,
    Cancelled,
    Empty,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSource {
    Hotkey,
    Tray,
    Button,
    Cli,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateEvent {
    pub phase: CapturePhase,
    pub source: CaptureSource,
}

#[derive(Debug, Clone)]
pub struct OcrSnapshot {
    pub id: String,
    pub raw: RawOcrOutput,
    pub duration_ms: u64,
    pub timestamp_ms: u64,
    pub thumbnail_data_url: Option<String>,
}

impl OcrSnapshot {
    pub fn render(&self, mode: PostProcessMode, clipboard_copied: bool) -> OcrResult {
        let text = crate::ocr::postprocess::format_ocr(&self.raw, mode);
        OcrResult {
            id: self.id.clone(),
            text,
            raw_text: self.raw.raw_text.clone(),
            mode,
            engine: self.raw.engine.clone(),
            languages: self.raw.languages.clone(),
            dims: self.raw.dims,
            words: self.raw.words,
            mean_confidence: self.raw.mean_confidence,
            was_inverted: self.raw.was_inverted,
            psm_used: self.raw.psm_used,
            duration_ms: self.duration_ms,
            clipboard_copied,
            warnings: self.raw.warnings.clone(),
            timestamp_ms: self.timestamp_ms,
            thumbnail_data_url: self.thumbnail_data_url.clone(),
        }
    }
}

pub struct AppState {
    in_flight: Arc<AtomicBool>,
    active_cancel: Mutex<Option<CancelToken>>,
    pub clipboard: ClipboardHolder,
    pub last_snapshot: Mutex<Option<OcrSnapshot>>,
    pub settings: RwLock<AppSettings>,
    pub history: Mutex<HistoryStore>,
    pub is_quitting: AtomicBool,
    pub shortcut_status: Mutex<ShortcutStatus>,
}

impl AppState {
    pub fn new(initial_settings: AppSettings, wayland_caveat: bool) -> Self {
        let shortcut = initial_settings.shortcut.clone();
        Self {
            in_flight: Arc::new(AtomicBool::new(false)),
            active_cancel: Mutex::new(None),
            clipboard: ClipboardHolder::new(),
            last_snapshot: Mutex::new(None),
            settings: RwLock::new(initial_settings),
            history: Mutex::new(HistoryStore::default()),
            is_quitting: AtomicBool::new(false),
            shortcut_status: Mutex::new(ShortcutStatus {
                shortcut,
                registered: false,
                error: None,
                wayland_caveat,
            }),
        }
    }

    /// Acquires single-flight ownership for a capture run.
    pub fn begin_capture(&self) -> SnapResult<CaptureGuard<'_>> {
        if self
            .in_flight
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(SnapReadError::already_in_progress());
        }
        let token = CancelToken::new();
        if let Ok(mut slot) = self.active_cancel.lock() {
            *slot = Some(token.clone());
        }
        Ok(CaptureGuard {
            state: self,
            cancel: token,
        })
    }

    /// Signals the active capture (if any) to cancel. Returns `true` if one was running.
    pub fn cancel_active(&self) -> bool {
        if let Ok(slot) = self.active_cancel.lock() {
            if let Some(token) = slot.as_ref() {
                token.cancel();
                return true;
            }
        }
        false
    }

    pub fn is_capturing(&self) -> bool {
        self.in_flight.load(Ordering::SeqCst)
    }

    pub fn settings_snapshot(&self) -> AppSettings {
        self.settings
            .read()
            .map(|s| s.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    pub fn shortcut_status_snapshot(&self) -> ShortcutStatus {
        self.shortcut_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    pub fn set_shortcut_status(&self, status: ShortcutStatus) {
        if let Ok(mut slot) = self.shortcut_status.lock() {
            *slot = status;
        }
    }
}

/// RAII guard releasing the single-flight flag and clearing the cancel token on drop.
pub struct CaptureGuard<'a> {
    state: &'a AppState,
    pub cancel: CancelToken,
}

impl Drop for CaptureGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.state.active_cancel.lock() {
            *slot = None;
        }
        self.state.in_flight.store(false, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_flight_guard_rejects_overlap_and_releases_on_drop() {
        let state = AppState::new(AppSettings::default(), false);
        assert!(!state.is_capturing());
        {
            let guard = state.begin_capture().expect("first capture");
            assert!(state.is_capturing());
            assert!(state.begin_capture().is_err());
            assert!(state.cancel_active());
            assert!(guard.cancel.is_cancelled());
        }
        assert!(!state.is_capturing());
        assert!(!state.cancel_active());
        assert!(state.begin_capture().is_ok());
    }

    #[test]
    fn reformat_last_renders_without_resnipping() {
        use crate::ocr::types::RawOcrOutput;
        let state = AppState::new(AppSettings::default(), false);
        assert!(crate::pipeline::reformat_last(&state, PostProcessMode::SingleLine).is_none());

        let snapshot = OcrSnapshot {
            id: "ocr-1".to_string(),
            raw: RawOcrOutput {
                engine: "tesseract".to_string(),
                languages: "eng".to_string(),
                raw_text: "line one\nline two".to_string(),
                lines: Vec::new(),
                words: 4,
                mean_confidence: Some(95.0),
                was_inverted: false,
                psm_used: 6,
                dims: [120, 40],
                warnings: Vec::new(),
            },
            duration_ms: 15,
            timestamp_ms: 1000,
            thumbnail_data_url: None,
        };
        *state.last_snapshot.lock().unwrap() = Some(snapshot);

        let single = crate::pipeline::reformat_last(&state, PostProcessMode::SingleLine)
            .expect("reformatted single line");
        assert_eq!(single.text, "line one line two");
        assert_eq!(single.mode, PostProcessMode::SingleLine);
        assert!(!single.clipboard_copied);

        let code = crate::pipeline::reformat_last(&state, PostProcessMode::MarkdownCode)
            .expect("reformatted code");
        assert_eq!(code.text, "```\nline one\nline two\n```");
    }
}
