pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod process;
pub mod windows;

use crate::error::SnapResult;
use crate::state::CancelToken;
use std::path::Path;
use std::time::Duration;

pub const CAPTURE_TIMEOUT: Duration = Duration::from_secs(60);

pub fn os_name() -> &'static str {
    std::env::consts::OS
}

pub fn session_type() -> &'static str {
    #[cfg(target_os = "linux")]
    {
        linux::detect_session_type().as_str()
    }
    #[cfg(not(target_os = "linux"))]
    {
        "native"
    }
}

pub fn desktop_env() -> String {
    #[cfg(target_os = "linux")]
    {
        linux::detect_desktop_env()
    }
    #[cfg(target_os = "macos")]
    {
        "aqua".to_string()
    }
    #[cfg(target_os = "windows")]
    {
        "windows".to_string()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        "unknown".to_string()
    }
}

pub fn snipper_info() -> (bool, Option<String>) {
    #[cfg(target_os = "macos")]
    {
        macos::snipper_info()
    }
    #[cfg(target_os = "windows")]
    {
        windows::snipper_info()
    }
    #[cfg(target_os = "linux")]
    {
        linux::snipper_info()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        (false, None)
    }
}

pub fn missing_snipper_hint() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        Some(linux::install_hint_for_linux())
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

pub fn screen_recording_granted() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        macos::screen_recording_granted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

pub fn open_permission_settings() -> SnapResult<()> {
    #[cfg(target_os = "macos")]
    {
        macos::open_permission_settings()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(crate::error::SnapReadError::capture_failed(
            "Opening OS permission settings is only supported on macOS.",
        ))
    }
}

pub fn capture_region(output: &Path, cancel: &CancelToken) -> SnapResult<()> {
    #[cfg(target_os = "macos")]
    {
        macos::capture_region(output, cancel, CAPTURE_TIMEOUT)
    }
    #[cfg(target_os = "windows")]
    {
        windows::capture_region(output, cancel, CAPTURE_TIMEOUT)
    }
    #[cfg(target_os = "linux")]
    {
        linux::capture_region(output, cancel, CAPTURE_TIMEOUT)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = (output, cancel);
        Err(crate::error::SnapReadError::missing_capture_backend(
            "Screen capture is not supported on this platform.",
            "",
        ))
    }
}
