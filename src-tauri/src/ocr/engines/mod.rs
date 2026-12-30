pub mod tesseract;

#[cfg(target_os = "macos")]
pub mod macos_vision;

// Keep `windows_ocr` compiled cross-platform so its pure clamping and CJK unit tests run on every OS.
pub mod windows_ocr;
