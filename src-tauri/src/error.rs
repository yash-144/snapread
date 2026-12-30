use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Cancelled,
    AlreadyInProgress,
    Timeout,
    PermissionDenied,
    MissingCaptureBackend,
    CaptureFailed,
    InvalidImage,
    MissingOcrEngine,
    MissingLanguagePack,
    OcrFailed,
    EmptyOcrResult,
    ClipboardFailed,
    ShortcutConflict,
    ShortcutInvalid,
    Io,
    Internal,
}

#[derive(Debug, Clone, Serialize, Deserialize, Error)]
#[error("{message}")]
pub struct SnapReadError {
    pub kind: ErrorKind,
    pub message: String,
    pub detail: Option<String>,
    pub install_hint: Option<String>,
    pub text: Option<String>,
}

pub type SnapResult<T> = Result<T, SnapReadError>;

impl SnapReadError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            detail: None,
            install_hint: None,
            text: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let d = detail.into();
        if !d.is_empty() {
            self.detail = Some(d);
        }
        self
    }

    pub fn with_install_hint(mut self, hint: impl Into<String>) -> Self {
        let h = hint.into();
        if !h.is_empty() {
            self.install_hint = Some(h);
        }
        self
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    pub fn cancelled() -> Self {
        Self::new(ErrorKind::Cancelled, "Capture cancelled.")
    }

    pub fn already_in_progress() -> Self {
        Self::new(
            ErrorKind::AlreadyInProgress,
            "A capture is already in progress.",
        )
    }

    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Timeout, message)
    }

    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::PermissionDenied, message)
    }

    pub fn missing_capture_backend(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::MissingCaptureBackend, message).with_install_hint(hint)
    }

    pub fn capture_failed(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::CaptureFailed, message)
    }

    pub fn invalid_image(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidImage, message)
    }

    pub fn missing_ocr_engine(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::MissingOcrEngine, message).with_install_hint(hint)
    }

    pub fn missing_language_pack(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self::new(ErrorKind::MissingLanguagePack, message).with_install_hint(hint)
    }

    pub fn ocr_failed(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::OcrFailed, message)
    }

    pub fn empty_ocr_result() -> Self {
        Self::new(
            ErrorKind::EmptyOcrResult,
            "No text was recognized in the selected region.",
        )
    }

    pub fn clipboard_failed(
        message: impl Into<String>,
        text: Option<String>,
        detail: Option<String>,
    ) -> Self {
        let mut err = Self::new(ErrorKind::ClipboardFailed, message);
        err.text = text;
        err.detail = detail.filter(|s| !s.is_empty());
        err
    }

    pub fn shortcut_conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::ShortcutConflict, message)
    }

    pub fn shortcut_invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::ShortcutInvalid, message)
    }

    pub fn io(message: impl Into<String>, err: std::io::Error) -> Self {
        Self::new(ErrorKind::Io, message).with_detail(err.to_string())
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_tagged_error_with_text_for_clipboard_failure() {
        let err = SnapReadError::clipboard_failed(
            "Clipboard unavailable.",
            Some("preserved text".to_string()),
            Some("backend busy".to_string()),
        );
        let json = serde_json::to_value(&err).expect("serialize error");
        assert_eq!(json["kind"], "clipboard_failed");
        assert_eq!(json["message"], "Clipboard unavailable.");
        assert_eq!(json["detail"], "backend busy");
        assert_eq!(json["text"], "preserved text");
        assert!(json["install_hint"].is_null());

        let cancelled = serde_json::to_value(SnapReadError::cancelled()).expect("serialize");
        assert_eq!(cancelled["kind"], "cancelled");
    }
}
