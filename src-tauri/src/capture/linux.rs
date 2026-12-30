use crate::capture::process::run_with_timeout;
use crate::error::{ErrorKind, SnapReadError, SnapResult};
use crate::state::CancelToken;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionType {
    Wayland,
    X11,
    Unknown,
}

impl SessionType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wayland => "wayland",
            Self::X11 => "x11",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxSnipper {
    SlurpGrim,
    Spectacle,
    GnomeScreenshot,
    Flameshot,
    Maim,
    Scrot,
    Import,
}

impl LinuxSnipper {
    pub fn name(self) -> &'static str {
        match self {
            Self::SlurpGrim => "slurp+grim",
            Self::Spectacle => "spectacle",
            Self::GnomeScreenshot => "gnome-screenshot",
            Self::Flameshot => "flameshot",
            Self::Maim => "maim",
            Self::Scrot => "scrot",
            Self::Import => "import",
        }
    }
}

pub fn detect_session_type() -> SessionType {
    detect_session_from_vars(
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("DISPLAY").ok().as_deref(),
    )
}

pub fn detect_session_from_vars(
    xdg_session: Option<&str>,
    wayland_display: Option<&str>,
    x11_display: Option<&str>,
) -> SessionType {
    if let Some(s) = xdg_session {
        let lower = s.trim().to_ascii_lowercase();
        if lower == "wayland" {
            return SessionType::Wayland;
        }
        if lower == "x11" {
            return SessionType::X11;
        }
    }
    if wayland_display
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return SessionType::Wayland;
    }
    if x11_display.map(|v| !v.trim().is_empty()).unwrap_or(false) {
        return SessionType::X11;
    }
    SessionType::Unknown
}

pub fn detect_desktop_env() -> String {
    std::env::var("XDG_CURRENT_DESKTOP")
        .or_else(|_| std::env::var("DESKTOP_SESSION"))
        .unwrap_or_else(|_| "unknown".to_string())
        .trim()
        .to_ascii_lowercase()
}

pub fn command_exists(cmd: &str) -> bool {
    which::which(cmd).is_ok()
}

/// Pure, session-aware snipper selection planner.
/// X11-only tools (`maim`, `scrot`, `import`) are never selected under pure Wayland.
pub fn plan_snippers<F>(session: SessionType, desktop_env: &str, mut exists: F) -> Vec<LinuxSnipper>
where
    F: FnMut(&str) -> bool,
{
    let desktop = desktop_env.to_ascii_lowercase();
    let is_kde = desktop.contains("kde") || desktop.contains("plasma");
    let is_gnome = desktop.contains("gnome") || desktop.contains("ubuntu");

    let has_slurp_grim = exists("slurp") && exists("grim");
    let has_spectacle = exists("spectacle");
    let has_gnome = exists("gnome-screenshot");
    let has_flameshot = exists("flameshot");
    let has_maim = exists("maim");
    let has_scrot = exists("scrot");
    let has_import = exists("import");

    let mut plan = Vec::new();
    let mut push = |cond: bool, tool: LinuxSnipper| {
        if cond && !plan.contains(&tool) {
            plan.push(tool);
        }
    };

    match session {
        SessionType::Wayland => {
            if is_kde {
                push(has_spectacle, LinuxSnipper::Spectacle);
                push(has_flameshot, LinuxSnipper::Flameshot);
                push(has_slurp_grim, LinuxSnipper::SlurpGrim);
                push(has_gnome, LinuxSnipper::GnomeScreenshot);
            } else if is_gnome {
                push(has_gnome, LinuxSnipper::GnomeScreenshot);
                push(has_flameshot, LinuxSnipper::Flameshot);
                push(has_spectacle, LinuxSnipper::Spectacle);
                push(has_slurp_grim, LinuxSnipper::SlurpGrim);
            } else {
                // wlroots / Hyprland / Sway / River / Niri default.
                push(has_slurp_grim, LinuxSnipper::SlurpGrim);
                push(has_spectacle, LinuxSnipper::Spectacle);
                push(has_gnome, LinuxSnipper::GnomeScreenshot);
                push(has_flameshot, LinuxSnipper::Flameshot);
            }
        }
        SessionType::X11 | SessionType::Unknown => {
            if is_kde {
                push(has_spectacle, LinuxSnipper::Spectacle);
            } else if is_gnome {
                push(has_gnome, LinuxSnipper::GnomeScreenshot);
            }
            push(has_maim, LinuxSnipper::Maim);
            push(has_scrot, LinuxSnipper::Scrot);
            push(has_flameshot, LinuxSnipper::Flameshot);
            push(has_gnome, LinuxSnipper::GnomeScreenshot);
            push(has_spectacle, LinuxSnipper::Spectacle);
            push(has_import, LinuxSnipper::Import);
        }
    }

    plan
}

pub fn snipper_info() -> (bool, Option<String>) {
    let plan = plan_snippers(detect_session_type(), &detect_desktop_env(), command_exists);
    match plan.first() {
        Some(tool) => (true, Some(tool.name().to_string())),
        None => (false, None),
    }
}

pub fn install_hint_for_linux() -> String {
    let session = detect_session_type();
    if command_exists("pacman") {
        match session {
            SessionType::Wayland => "sudo pacman -S slurp grim".to_string(),
            _ => "sudo pacman -S maim".to_string(),
        }
    } else if command_exists("dnf") {
        match session {
            SessionType::Wayland => "sudo dnf install slurp grim".to_string(),
            _ => "sudo dnf install maim".to_string(),
        }
    } else if command_exists("apt-get") {
        match session {
            SessionType::Wayland => "sudo apt-get install -y slurp grim".to_string(),
            _ => "sudo apt-get install -y maim".to_string(),
        }
    } else {
        match session {
            SessionType::Wayland => {
                "Install slurp + grim, spectacle, or gnome-screenshot.".to_string()
            }
            _ => "Install maim, scrot, flameshot, spectacle, or gnome-screenshot.".to_string(),
        }
    }
}

/// Validates `slurp` geometry output (`"X,Y WxH"`) strictly without invoking a shell.
pub fn is_valid_slurp_geometry(raw: &str) -> bool {
    let trimmed = raw.trim();
    let mut parts = trimmed.split_whitespace();
    let (Some(pos), Some(size), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let Some((x_s, y_s)) = pos.split_once(',') else {
        return false;
    };
    let Some((w_s, h_s)) = size.split_once('x') else {
        return false;
    };
    let (Ok(_x), Ok(_y), Ok(w), Ok(h)) = (
        x_s.parse::<u32>(),
        y_s.parse::<u32>(),
        w_s.parse::<u32>(),
        h_s.parse::<u32>(),
    ) else {
        return false;
    };
    w > 0 && h > 0
}

pub fn has_png_magic(bytes: &[u8]) -> bool {
    bytes.len() >= PNG_MAGIC.len() && &bytes[..PNG_MAGIC.len()] == PNG_MAGIC
}

pub fn capture_region(output: &Path, cancel: &CancelToken, timeout: Duration) -> SnapResult<()> {
    let session = detect_session_type();
    let desktop = detect_desktop_env();
    let plan = plan_snippers(session, &desktop, command_exists);

    if plan.is_empty() {
        return Err(SnapReadError::missing_capture_backend(
            format!(
                "No supported capture tool found for {} session.",
                session.as_str()
            ),
            install_hint_for_linux(),
        ));
    }

    let mut last_error: Option<SnapReadError> = None;

    for snipper in plan {
        match run_snipper(snipper, output, cancel, timeout) {
            Ok(()) => return Ok(()),
            // NEVER fall through on user cancel or timeout!
            Err(err) if matches!(err.kind, ErrorKind::Cancelled | ErrorKind::Timeout) => {
                return Err(err);
            }
            Err(err) => {
                log::warn!("Snipper {} failed: {}", snipper.name(), err.message);
                last_error = Some(err);
            }
        }
    }

    Err(last_error.unwrap_or_else(|| {
        SnapReadError::missing_capture_backend(
            "No supported capture tool succeeded.",
            install_hint_for_linux(),
        )
    }))
}

fn run_snipper(
    snipper: LinuxSnipper,
    output: &Path,
    cancel: &CancelToken,
    timeout: Duration,
) -> SnapResult<()> {
    match snipper {
        LinuxSnipper::SlurpGrim => {
            let mut slurp_cmd = Command::new("slurp");
            let slurp_out = run_with_timeout(&mut slurp_cmd, None, timeout, cancel, "slurp")?;
            let stdout = String::from_utf8_lossy(&slurp_out.stdout)
                .trim()
                .to_string();
            let stderr = String::from_utf8_lossy(&slurp_out.stderr)
                .trim()
                .to_string();

            if !slurp_out.status.success() {
                if slurp_out.status.code() == Some(1) && stdout.is_empty() {
                    return Err(SnapReadError::cancelled());
                }
                if stderr.to_ascii_lowercase().contains("cancelled") {
                    return Err(SnapReadError::cancelled());
                }
                return Err(
                    SnapReadError::capture_failed("slurp region selection failed.")
                        .with_detail(stderr),
                );
            }

            if !is_valid_slurp_geometry(&stdout) {
                return Err(SnapReadError::capture_failed(
                    "slurp returned invalid region geometry.",
                )
                .with_detail(stdout));
            }

            let mut grim_cmd = Command::new("grim");
            grim_cmd.args(["-g", &stdout]).arg(output);
            let grim_out = run_with_timeout(&mut grim_cmd, None, timeout, cancel, "grim")?;
            if !grim_out.status.success() {
                let g_err = String::from_utf8_lossy(&grim_out.stderr).trim().to_string();
                return Err(SnapReadError::capture_failed(
                    "grim failed to capture the selected region.",
                )
                .with_detail(g_err));
            }
            ensure_non_empty(output)
        }
        LinuxSnipper::Flameshot => {
            let mut cmd = Command::new("flameshot");
            cmd.args(["gui", "-r"]);
            let out = run_with_timeout(&mut cmd, None, timeout, cancel, "flameshot")?;
            if out.status.code() == Some(2) || (out.status.success() && out.stdout.is_empty()) {
                return Err(SnapReadError::cancelled());
            }
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(
                    SnapReadError::capture_failed("flameshot capture failed.").with_detail(stderr)
                );
            }
            if !has_png_magic(&out.stdout) {
                return Err(SnapReadError::capture_failed(
                    "flameshot did not return valid PNG data.",
                ));
            }
            std::fs::write(output, &out.stdout).map_err(|err| {
                SnapReadError::io("Unable to write flameshot capture image.", err)
            })?;
            Ok(())
        }
        LinuxSnipper::Spectacle => {
            let mut cmd = Command::new("spectacle");
            cmd.args(["-b", "-n", "-r", "-o"]).arg(output);
            let out = run_with_timeout(&mut cmd, None, timeout, cancel, "spectacle")?;
            let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
            if matches!(out.status.code(), Some(0) | Some(1)) && size == 0 {
                return Err(SnapReadError::cancelled());
            }
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(
                    SnapReadError::capture_failed("spectacle capture failed.").with_detail(stderr)
                );
            }
            ensure_non_empty(output)
        }
        LinuxSnipper::GnomeScreenshot => {
            let mut cmd = Command::new("gnome-screenshot");
            cmd.args(["-a", "-f"]).arg(output);
            let out = run_with_timeout(&mut cmd, None, timeout, cancel, "gnome-screenshot")?;
            let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
            if out.status.success() && size == 0 {
                return Err(SnapReadError::cancelled());
            }
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(
                    SnapReadError::capture_failed("gnome-screenshot capture failed.")
                        .with_detail(stderr),
                );
            }
            ensure_non_empty(output)
        }
        LinuxSnipper::Maim => {
            let mut cmd = Command::new("maim");
            cmd.arg("-s").arg(output);
            let out = run_with_timeout(&mut cmd, None, timeout, cancel, "maim")?;
            let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
            if matches!(out.status.code(), Some(0) | Some(1)) && size == 0 {
                return Err(SnapReadError::cancelled());
            }
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(
                    SnapReadError::capture_failed("maim capture failed.").with_detail(stderr)
                );
            }
            ensure_non_empty(output)
        }
        LinuxSnipper::Scrot => {
            let mut cmd = Command::new("scrot");
            cmd.arg("-s").arg(output);
            let out = run_with_timeout(&mut cmd, None, timeout, cancel, "scrot")?;
            let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
            if matches!(out.status.code(), Some(0) | Some(1)) && size == 0 {
                return Err(SnapReadError::cancelled());
            }
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(
                    SnapReadError::capture_failed("scrot capture failed.").with_detail(stderr)
                );
            }
            ensure_non_empty(output)
        }
        LinuxSnipper::Import => {
            let mut cmd = Command::new("import");
            cmd.arg(output);
            let out = run_with_timeout(&mut cmd, None, timeout, cancel, "import")?;
            let size = std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
            if matches!(out.status.code(), Some(0) | Some(1)) && size == 0 {
                return Err(SnapReadError::cancelled());
            }
            if !out.status.success() {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(
                    SnapReadError::capture_failed("ImageMagick import failed.").with_detail(stderr)
                );
            }
            ensure_non_empty(output)
        }
    }
}

fn ensure_non_empty(path: &Path) -> SnapResult<()> {
    let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        return Err(SnapReadError::cancelled());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_session_type_correctly() {
        assert_eq!(
            detect_session_from_vars(Some("wayland"), None, Some(":0")),
            SessionType::Wayland
        );
        assert_eq!(
            detect_session_from_vars(Some("x11"), Some("wayland-0"), Some(":0")),
            SessionType::X11
        );
        assert_eq!(
            detect_session_from_vars(None, Some("wayland-1"), Some(":0")),
            SessionType::Wayland
        );
        assert_eq!(
            detect_session_from_vars(None, None, Some(":0")),
            SessionType::X11
        );
        assert_eq!(
            detect_session_from_vars(None, None, None),
            SessionType::Unknown
        );
    }

    #[test]
    fn plans_snippers_by_session_and_desktop() {
        let all = |_: &str| true;
        let wayland_hypr = plan_snippers(SessionType::Wayland, "Hyprland", all);
        assert_eq!(wayland_hypr[0], LinuxSnipper::SlurpGrim);
        assert!(!wayland_hypr.contains(&LinuxSnipper::Scrot));
        assert!(!wayland_hypr.contains(&LinuxSnipper::Maim));

        let wayland_kde = plan_snippers(SessionType::Wayland, "KDE", all);
        assert_eq!(wayland_kde[0], LinuxSnipper::Spectacle);

        let wayland_gnome = plan_snippers(SessionType::Wayland, "ubuntu:GNOME", all);
        assert_eq!(wayland_gnome[0], LinuxSnipper::GnomeScreenshot);

        let x11_i3 = plan_snippers(SessionType::X11, "i3", all);
        assert_eq!(x11_i3[0], LinuxSnipper::Maim);
        assert!(x11_i3.contains(&LinuxSnipper::Scrot));
        assert!(!x11_i3.contains(&LinuxSnipper::SlurpGrim));
    }

    #[test]
    fn validates_slurp_geometry_and_png_magic() {
        assert!(is_valid_slurp_geometry("120,45 640x320"));
        assert!(is_valid_slurp_geometry("0,0 1x1\n"));
        assert!(!is_valid_slurp_geometry(""));
        assert!(!is_valid_slurp_geometry("120,45 0x320"));
        assert!(!is_valid_slurp_geometry("120,45 640x320; rm -rf /"));
        assert!(!is_valid_slurp_geometry("-10,20 100x50"));

        assert!(has_png_magic(b"\x89PNG\r\n\x1a\nrest"));
        assert!(!has_png_magic(b"not a png"));
    }
}
