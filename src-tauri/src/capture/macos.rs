use crate::capture::process::run_with_timeout;
use crate::error::{SnapReadError, SnapResult};
use crate::state::CancelToken;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const SCREENCAPTURE_BIN: &str = "/usr/sbin/screencapture";
const OPEN_BIN: &str = "/usr/bin/open";
const SCREEN_RECORDING_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

pub fn screen_recording_granted() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: CGPreflightScreenCaptureAccess takes no arguments and performs a read-only TCC check.
        Some(unsafe { CGPreflightScreenCaptureAccess() })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

pub fn request_screen_recording_access() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: CGRequestScreenCaptureAccess takes no arguments and asks macOS to prompt/register TCC.
        Some(unsafe { CGRequestScreenCaptureAccess() })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

pub fn snipper_info() -> (bool, Option<String>) {
    let available = Path::new(SCREENCAPTURE_BIN).is_file() || which::which("screencapture").is_ok();
    (available, available.then(|| "screencapture".to_string()))
}

pub fn open_permission_settings() -> SnapResult<()> {
    let status = Command::new(OPEN_BIN)
        .arg(SCREEN_RECORDING_URL)
        .status()
        .map_err(|err| {
            SnapReadError::capture_failed("Unable to open macOS System Settings.")
                .with_detail(err.to_string())
        })?;
    if !status.success() {
        return Err(SnapReadError::capture_failed(
            "macOS System Settings returned a non-zero exit status.",
        ));
    }
    Ok(())
}

pub fn capture_region(output: &Path, cancel: &CancelToken, timeout: Duration) -> SnapResult<()> {
    // Do not hard-block or spawn CGRequestScreenCaptureAccess() before `screencapture`:
    // macOS can allow `/usr/sbin/screencapture` even while a cached preflight lags, and
    // calling both at once creates competing dialogs. Request access only on real denial.
    let preflight_denied = screen_recording_granted() == Some(false);

    let binary = if Path::new(SCREENCAPTURE_BIN).is_file() {
        SCREENCAPTURE_BIN
    } else {
        "screencapture"
    };

    let mut cmd = Command::new(binary);
    cmd.args(["-i", "-x", "-t", "png", "-o"]).arg(output);

    let start = std::time::Instant::now();
    let out = run_with_timeout(&mut cmd, None, timeout, cancel, "screencapture")?;
    let elapsed = start.elapsed();
    let code = out.status.code();
    let file_size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);

    // macOS `screencapture` exits 0 (or 1 on newer builds) without writing a file when cancelled with Esc.
    if (code == Some(0) || code == Some(1)) && file_size == 0 {
        if preflight_denied
            && screen_recording_granted() == Some(false)
            && elapsed < Duration::from_millis(250)
        {
            let _ = request_screen_recording_access();
            return Err(SnapReadError::permission_denied(
                "Screen Recording permission is not active for this build of SnapRead.",
            )
            .with_detail(
                "Enable SnapRead in System Settings > Privacy & Security > Screen Recording, then quit & reopen SnapRead.",
            ));
        }
        return Err(SnapReadError::cancelled());
    }

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let lower = stderr.to_lowercase();
        if preflight_denied
            || lower.contains("could not create image")
            || lower.contains("not permitted")
            || lower.contains("permission")
        {
            let _ = request_screen_recording_access();
            return Err(SnapReadError::permission_denied(
                "Screen Recording permission is not active for this build of SnapRead.",
            )
            .with_detail(if stderr.is_empty() {
                "Enable SnapRead in System Settings > Privacy & Security > Screen Recording, then quit & reopen SnapRead.".to_string()
            } else {
                stderr
            }));
        }
        return Err(
            SnapReadError::capture_failed("macOS screen capture failed.").with_detail(stderr),
        );
    }

    Ok(())
}
