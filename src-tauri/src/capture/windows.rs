use crate::error::{SnapReadError, SnapResult};
use crate::state::CancelToken;
#[cfg(target_os = "windows")]
use arboard::Clipboard;
#[cfg(target_os = "windows")]
use image::RgbaImage;
use std::path::Path;
#[cfg(target_os = "windows")]
use std::thread;
use std::time::Duration;
#[cfg(target_os = "windows")]
use std::time::Instant;

#[cfg(target_os = "windows")]
#[link(name = "user32")]
extern "system" {
    fn GetClipboardSequenceNumber() -> u32;
}

#[cfg(target_os = "windows")]
#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: isize,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show_cmd: i32,
    ) -> isize;
}

#[cfg(target_os = "windows")]
fn clipboard_sequence_number() -> u32 {
    // SAFETY: GetClipboardSequenceNumber takes no parameters and returns a monotonic counter.
    unsafe { GetClipboardSequenceNumber() }
}

#[cfg(target_os = "windows")]
fn launch_screenclip_uri() -> SnapResult<()> {
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let uri: Vec<u16> = "ms-screenclip:\0".encode_utf16().collect();
    // SW_SHOWNORMAL = 1
    // SAFETY: Null-terminated UTF-16 strings outlive the synchronous ShellExecuteW call.
    let rc = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            uri.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    // Per Win32 docs, values > 32 indicate success.
    if rc <= 32 {
        return Err(SnapReadError::capture_failed(
            "Unable to launch Windows Snipping Tool (ms-screenclip:).",
        )
        .with_detail(format!("ShellExecuteW returned {rc}")));
    }
    Ok(())
}

pub fn snipper_info() -> (bool, Option<String>) {
    (true, Some("ms-screenclip".to_string()))
}

pub fn capture_region(output: &Path, cancel: &CancelToken, timeout: Duration) -> SnapResult<()> {
    #[cfg(target_os = "windows")]
    {
        let seq_before = clipboard_sequence_number();
        launch_screenclip_uri()?;
        wait_for_new_clipboard_image(output, seq_before, cancel, timeout)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (output, cancel, timeout);
        Err(SnapReadError::capture_failed(
            "Windows capture is not supported on this platform.",
        ))
    }
}

#[cfg(target_os = "windows")]
fn wait_for_new_clipboard_image(
    output: &Path,
    seq_before: u32,
    cancel: &CancelToken,
    timeout: Duration,
) -> SnapResult<()> {
    let mut clipboard = Clipboard::new().map_err(|err| {
        SnapReadError::capture_failed("Unable to access clipboard for Windows snip.")
            .with_detail(err.to_string())
    })?;
    let start = Instant::now();

    while start.elapsed() < timeout {
        if cancel.is_cancelled() {
            return Err(SnapReadError::cancelled());
        }

        // Guard against grabbing a stale pre-existing clipboard image.
        let seq_now = clipboard_sequence_number();
        if seq_now != seq_before {
            if let Ok(img) = clipboard.get_image() {
                let width = u32::try_from(img.width)
                    .map_err(|_| SnapReadError::invalid_image("Invalid clipboard image width."))?;
                let height = u32::try_from(img.height)
                    .map_err(|_| SnapReadError::invalid_image("Invalid clipboard image height."))?;
                let rgba = RgbaImage::from_raw(width, height, img.bytes.into_owned()).ok_or_else(
                    || SnapReadError::invalid_image("Clipboard image could not be decoded."),
                )?;
                rgba.save(output).map_err(|err| {
                    SnapReadError::capture_failed("Failed to save captured clipboard image.")
                        .with_detail(err.to_string())
                })?;
                return Ok(());
            }
        }

        thread::sleep(Duration::from_millis(80));
    }

    Err(SnapReadError::timeout(
        "Timed out waiting for a snip from Windows Snipping Tool.",
    ))
}

#[allow(dead_code)]
pub fn sequence_changed(before: u32, after: u32) -> bool {
    before != after
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequence_guard_ignores_unchanged_clipboard() {
        assert!(!sequence_changed(10, 10));
        assert!(sequence_changed(10, 11));
        assert!(sequence_changed(u32::MAX, 0)); // wrap-around safe
    }
}
