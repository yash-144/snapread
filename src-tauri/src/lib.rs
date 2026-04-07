use anyhow::{anyhow, Context, Result};
use arboard::Clipboard;
use image::imageops::FilterType;
use image::DynamicImage;
use std::fs;
use std::path::Path;
use std::process::Command;

#[cfg(target_os = "windows")]
use image::RgbaImage;
#[cfg(target_os = "windows")]
use std::thread;
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};

#[tauri::command]
async fn capture_screen_text() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(run_capture_pipeline)
        .await
        .map_err(|err| format!("capture task failed: {err}"))?
        .map_err(|err| err.to_string())
}

#[tauri::command]
fn default_shortcut() -> &'static str {
    "CommandOrControl+Shift+X"
}

fn run_capture_pipeline() -> Result<String> {
    let work_dir = std::env::temp_dir().join("snapread");
    fs::create_dir_all(&work_dir).context("unable to create temporary working directory")?;

    let capture_path = work_dir.join("capture.png");
    let preprocessed_path = work_dir.join("capture.preprocessed.png");

    capture_region_to_file(&capture_path)?;
    preprocess_for_ocr(&capture_path, &preprocessed_path)?;

    let text = run_tesseract_ocr(&preprocessed_path)?;
    let normalized = text.trim().to_owned();
    if normalized.is_empty() {
        return Err(anyhow!(
            "OCR result was empty. Try a tighter snip or verify Tesseract language data."
        ));
    }

    let mut clipboard = Clipboard::new().context("unable to access clipboard")?;
    clipboard
        .set_text(normalized.clone())
        .context("unable to copy OCR text to clipboard")?;

    Ok(normalized)
}

fn preprocess_for_ocr(input: &Path, output: &Path) -> Result<()> {
    let image = image::open(input).context("failed to load captured image")?;
    let luma = image.to_luma8();
    let upscaled = image::imageops::resize(
        &luma,
        luma.width().saturating_mul(2).max(1),
        luma.height().saturating_mul(2).max(1),
        FilterType::CatmullRom,
    );

    DynamicImage::ImageLuma8(upscaled)
        .save(output)
        .context("failed to save preprocessed image")?;

    Ok(())
}

fn run_tesseract_ocr(image_path: &Path) -> Result<String> {
    let language = std::env::var("SNAPREAD_OCR_LANG")
        .or_else(|_| std::env::var("READMYSCREEN_OCR_LANG"))
        .unwrap_or_else(|_| "eng".to_string());

    #[cfg(target_os = "linux")]
    if !command_exists("tesseract") {
        return Err(anyhow!(linux_missing_tesseract_message()));
    }

    let output = Command::new("tesseract")
        .arg(image_path)
        .arg("stdout")
        .args(["--oem", "1", "--psm", "6", "-l"])
        .arg(language)
        .output()
        .context("failed to launch tesseract. Install it and ensure it is in PATH")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("tesseract failed: {stderr}"));
    }

    let recognized = String::from_utf8(output.stdout).context("tesseract returned invalid UTF-8")?;
    Ok(recognized)
}

#[cfg(target_os = "linux")]
fn capture_region_to_file(output: &Path) -> Result<()> {
    if command_exists("slurp") && command_exists("grim") {
        let script = format!("slurp | grim -g - {}", shell_quote(output));
        run_shell(&script).context("snip command failed (slurp + grim)")?;
        ensure_non_empty_file(output)?;
        return Ok(());
    }

    if command_exists("gnome-screenshot") {
        let status = Command::new("gnome-screenshot")
            .args(["-a", "-f"])
            .arg(output)
            .status()
            .context("failed to launch gnome-screenshot")?;

        if status.success() {
            ensure_non_empty_file(output)?;
            return Ok(());
        }
    }

    if command_exists("flameshot") {
        let script = format!("flameshot gui -r > {}", shell_quote(output));
        run_shell(&script).context("snip command failed (flameshot)")?;
        ensure_non_empty_file(output)?;
        return Ok(());
    }

    if command_exists("scrot") {
        let status = Command::new("scrot")
            .arg("-s")
            .arg(output)
            .status()
            .context("failed to launch scrot")?;

        if status.success() {
            ensure_non_empty_file(output)?;
            return Ok(());
        }
    }

    if command_exists("maim") {
        let status = Command::new("maim")
            .arg("-s")
            .arg(output)
            .status()
            .context("failed to launch maim")?;

        if status.success() {
            ensure_non_empty_file(output)?;
            return Ok(());
        }
    }

    if command_exists("import") {
        let status = Command::new("import")
            .arg(output)
            .status()
            .context("failed to launch ImageMagick import")?;

        if status.success() {
            ensure_non_empty_file(output)?;
            return Ok(());
        }
    }

    Err(anyhow!(linux_missing_snipper_message()))
}

#[cfg(target_os = "macos")]
fn capture_region_to_file(output: &Path) -> Result<()> {
    let status = Command::new("screencapture")
        .args(["-i", "-x"])
        .arg(output)
        .status()
        .context("failed to launch macOS snipper")?;

    if !status.success() {
        return Err(anyhow!("macOS snipper exited with status {status}"));
    }

    ensure_non_empty_file(output)?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn capture_region_to_file(output: &Path) -> Result<()> {
    let status = Command::new("cmd")
        .args(["/C", "start", "", "ms-screenclip:"])
        .status()
        .context("failed to launch Windows snipper")?;

    if !status.success() {
        return Err(anyhow!("Windows snipper exited with status {status}"));
    }

    wait_for_clipboard_image(output, Duration::from_secs(30))
}

#[cfg(target_os = "windows")]
fn wait_for_clipboard_image(output: &Path, timeout: Duration) -> Result<()> {
    let mut clipboard = Clipboard::new().context("unable to access clipboard")?;
    let start = Instant::now();

    while start.elapsed() < timeout {
        if let Ok(image) = clipboard.get_image() {
            let width = image.width as u32;
            let height = image.height as u32;
            let bytes = image.bytes.into_owned();

            let rgba = RgbaImage::from_raw(width, height, bytes)
                .ok_or_else(|| anyhow!("clipboard image could not be decoded"))?;
            rgba.save(output)
                .context("failed to persist clipboard image")?;

            ensure_non_empty_file(output)?;
            return Ok(());
        }

        thread::sleep(Duration::from_millis(120));
    }

    Err(anyhow!(
        "timed out waiting for snip image in clipboard. Try snipping again"
    ))
}

fn ensure_non_empty_file(path: &Path) -> Result<()> {
    let metadata = fs::metadata(path).with_context(|| format!("missing capture file: {}", path.display()))?;
    if metadata.len() == 0 {
        return Err(anyhow!("capture file is empty"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn command_exists(cmd: &str) -> bool {
    which::which(cmd).is_ok()
}

#[cfg(target_os = "linux")]
fn run_shell(script: &str) -> Result<()> {
    let status = Command::new("sh")
        .arg("-c")
        .arg(script)
        .status()
        .with_context(|| format!("failed to execute shell script: {script}"))?;

    if !status.success() {
        return Err(anyhow!("shell command exited with status {status}"));
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn shell_quote(path: &Path) -> String {
    let value = path.to_string_lossy();
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(target_os = "linux")]
fn linux_missing_snipper_message() -> String {
    let install_hint = if command_exists("apt-get") {
        "Install one of these:\n  sudo apt-get install -y gnome-screenshot\n  sudo apt-get install -y flameshot\n  sudo apt-get install -y slurp grim"
    } else if command_exists("pacman") {
        "Install one of these:\n  sudo pacman -S gnome-screenshot\n  sudo pacman -S flameshot\n  sudo pacman -S slurp grim"
    } else if command_exists("dnf") {
        "Install one of these:\n  sudo dnf install gnome-screenshot\n  sudo dnf install flameshot\n  sudo dnf install slurp grim"
    } else {
        "Install at least one snipper: gnome-screenshot, flameshot, or slurp+grim"
    };

    format!(
        "no supported snipper found. Checked: slurp+grim, gnome-screenshot, flameshot, scrot, maim, import.\n{}",
        install_hint
    )
}

#[cfg(target_os = "linux")]
fn linux_missing_tesseract_message() -> String {
    let install_hint = if command_exists("apt-get") {
        "Install OCR engine:\n  sudo apt-get install -y tesseract-ocr"
    } else if command_exists("pacman") {
        "Install OCR engine:\n  sudo pacman -S tesseract"
    } else if command_exists("dnf") {
        "Install OCR engine:\n  sudo dnf install tesseract"
    } else {
        "Install tesseract and ensure it is available in PATH"
    };

    format!("tesseract was not found in PATH.\n{}", install_hint)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![capture_screen_text, default_shortcut])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
