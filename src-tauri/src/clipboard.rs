use crate::error::{SnapReadError, SnapResult};
use arboard::Clipboard;
use std::sync::Mutex;

/// Persistent clipboard handle so X11 clipboard ownership survives after copy calls.
pub struct ClipboardHolder {
    inner: Mutex<Option<Clipboard>>,
}

impl Default for ClipboardHolder {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardHolder {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
        }
    }

    /// Copies text to the OS clipboard, preserving `text` inside `ClipboardFailed` on error.
    pub fn set_text(&self, text: &str) -> SnapResult<()> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        for attempt in 0..2 {
            if guard.is_none() {
                match Clipboard::new() {
                    Ok(cb) => *guard = Some(cb),
                    Err(err) => {
                        return Err(SnapReadError::clipboard_failed(
                            "Unable to access the system clipboard.",
                            Some(text.to_string()),
                            Some(err.to_string()),
                        ));
                    }
                }
            }

            let result = guard
                .as_mut()
                .expect("clipboard initialized")
                .set_text(text.to_owned());

            match result {
                Ok(()) => return Ok(()),
                Err(err) if attempt == 0 => {
                    // Drop potentially stale handle and retry once.
                    log::debug!("Clipboard set_text failed on first attempt ({err}); retrying.");
                    *guard = None;
                }
                Err(err) => {
                    *guard = None;
                    return Err(SnapReadError::clipboard_failed(
                        "Unable to copy text to the clipboard.",
                        Some(text.to_string()),
                        Some(err.to_string()),
                    ));
                }
            }
        }

        Err(SnapReadError::clipboard_failed(
            "Unable to copy text to the clipboard.",
            Some(text.to_string()),
            None,
        ))
    }
}
