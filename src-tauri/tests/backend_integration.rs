use image::{Rgb, RgbImage};
use snapread_lib::error::{ErrorKind, SnapReadError};
use snapread_lib::ocr::engine::OcrEngine;
use snapread_lib::ocr::engines::tesseract::TesseractEngine;
use snapread_lib::ocr::lang::validate_lang;
use snapread_lib::ocr::types::PostProcessMode;
use snapread_lib::pipeline::{self, CaptureOptions};
use snapread_lib::settings::AppSettings;
use snapread_lib::shortcut::ShortcutStatus;
use snapread_lib::state::{CapturePhase, CaptureSource, StateEvent};
use snapread_lib::temp::CaptureTempDir;
use std::path::PathBuf;

/// Minimal crisp 5x7 bitmap glyphs for synthetic cross-platform OCR tests.
fn glyph_5x7(ch: char) -> [&'static str; 7] {
    match ch {
        'A' => [
            ".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ],
        'D' => [
            "####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####.",
        ],
        'E' => [
            "#####", "#....", "#....", "####.", "#....", "#....", "#####",
        ],
        'H' => [
            "#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
        ],
        'L' => [
            "#....", "#....", "#....", "#....", "#....", "#....", "#####",
        ],
        'N' => [
            "#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#",
        ],
        'O' => [
            ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
        ],
        'P' => [
            "####.", "#...#", "#...#", "####.", "#....", "#....", "#....",
        ],
        'R' => [
            "####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#",
        ],
        'S' => [
            ".####", "#....", "#....", ".###.", "....#", "....#", "####.",
        ],
        ' ' => [
            ".....", ".....", ".....", ".....", ".....", ".....", ".....",
        ],
        _ => [
            ".....", ".....", ".....", ".....", ".....", ".....", ".....",
        ],
    }
}

fn render_text_png(text: &str, fg: [u8; 3], bg: [u8; 3], scale: u32) -> RgbImage {
    let margin = scale * 4;
    let char_w = 6 * scale;
    let width = margin * 2 + (text.len() as u32) * char_w;
    let height = margin * 2 + 7 * scale;
    let mut img = RgbImage::from_pixel(width, height, Rgb(bg));

    for (ci, ch) in text.chars().enumerate() {
        let rows = glyph_5x7(ch);
        let ox = margin + (ci as u32) * char_w;
        for (ry, row) in rows.iter().enumerate() {
            for (rx, b) in row.bytes().enumerate() {
                if b == b'#' {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            img.put_pixel(
                                ox + (rx as u32) * scale + dx,
                                margin + (ry as u32) * scale + dy,
                                Rgb(fg),
                            );
                        }
                    }
                }
            }
        }
    }
    img
}

#[test]
fn tesseract_round_trip_light_dark_blank_and_invalid_lang() {
    let engine = TesseractEngine::new();
    if engine.binary_path().is_none() {
        eprintln!("skipping real tesseract test: binary not found");
        return;
    }

    let temp = CaptureTempDir::new().expect("temp dir");

    // 1. Light background, dark text.
    let light_path = temp.path().join("light.png");
    let light_img = render_text_png("HELLO", [10, 10, 10], [250, 250, 250], 5);
    light_img.save(&light_path).expect("save light png");

    let light_res = pipeline::run_headless_file(&light_path, "eng", PostProcessMode::SingleLine)
        .expect("light OCR should succeed");
    assert!(
        light_res.text.to_ascii_uppercase().contains("HELLO"),
        "expected HELLO on light image, got {:?}",
        light_res.text
    );
    #[cfg(target_os = "macos")]
    assert_eq!(light_res.engine, "apple-vision");
    #[cfg(not(target_os = "macos"))]
    assert_eq!(light_res.engine, "tesseract");
    assert!(!light_res.was_inverted);
    assert!(light_res.thumbnail_data_url.is_some());

    // 2. Dark-mode background, light text.
    let dark_path = temp.path().join("dark.png");
    let dark_img = render_text_png("HELLO READ", [235, 240, 245], [22, 24, 30], 5);
    dark_img.save(&dark_path).expect("save dark png");

    let dark_res = pipeline::run_headless_file(&dark_path, "eng", PostProcessMode::SingleLine)
        .expect("dark OCR should succeed");
    assert!(
        dark_res.text.to_ascii_uppercase().contains("HELLO")
            && dark_res.text.to_ascii_uppercase().contains("READ"),
        "expected HELLO READ on dark image, got {:?}",
        dark_res.text
    );
    #[cfg(not(target_os = "macos"))]
    assert!(
        dark_res.was_inverted,
        "dark-mode PNG must trigger auto-invert on Tesseract"
    );

    // 2b. Explicitly verify Tesseract dark-mode inversion & recognition directly as well.
    {
        use snapread_lib::ocr::engine::OcrRequest;
        use snapread_lib::ocr::preprocess::preprocess_file;
        use snapread_lib::state::CancelToken;
        let (prep, _) = preprocess_file(&dark_path).expect("preprocess dark png");
        assert!(prep.was_inverted, "dark-mode PNG must trigger auto-invert");
        let cancel = CancelToken::new();
        let tess = engine
            .recognize(OcrRequest {
                image: &prep,
                lang: "eng",
                psm_override: None,
                cancel: &cancel,
            })
            .expect("direct tesseract dark OCR should succeed");
        assert_eq!(tess.engine, "tesseract");
        assert!(tess.raw_text.to_ascii_uppercase().contains("HELLO"));
    }

    // 3. Blank image -> EmptyOcrResult.
    let blank_path = temp.path().join("blank.png");
    RgbImage::from_pixel(160, 60, Rgb([245, 245, 245]))
        .save(&blank_path)
        .expect("save blank png");
    let blank_err = pipeline::run_headless_file(&blank_path, "eng", PostProcessMode::Auto)
        .expect_err("blank image must return empty error");
    assert_eq!(blank_err.kind, ErrorKind::EmptyOcrResult);

    // 4. Invalid language string -> MissingLanguagePack.
    let invalid_err = validate_lang("eng;rm -rf /").expect_err("invalid lang must fail");
    assert_eq!(invalid_err.kind, ErrorKind::MissingLanguagePack);

    // 5. Missing (syntactically valid) language pack -> MissingLanguagePack.
    let missing_err =
        pipeline::run_headless_file(&light_path, "zzz_nonexistent_lang", PostProcessMode::Auto)
            .expect_err("missing lang pack must fail");
    assert_eq!(missing_err.kind, ErrorKind::MissingLanguagePack);
}

#[cfg(unix)]
#[test]
fn subprocess_timeout_kills_slow_script_and_cancel_token_aborts_promptly() {
    use snapread_lib::capture::process::run_with_timeout;
    use snapread_lib::state::CancelToken;
    use std::process::Command;
    use std::thread;
    use std::time::{Duration, Instant};

    // 1. Slow script timeout.
    let cancel = CancelToken::new();
    let mut slow_cmd = Command::new("/bin/sh");
    slow_cmd.args(["-c", "sleep 10"]);
    let t0 = Instant::now();
    let err = run_with_timeout(
        &mut slow_cmd,
        None,
        Duration::from_millis(180),
        &cancel,
        "slow-script",
    )
    .err()
    .expect("slow script must time out");
    assert_eq!(err.kind, ErrorKind::Timeout);
    assert!(
        t0.elapsed() < Duration::from_secs(2),
        "timed out process must be killed promptly, took {:?}",
        t0.elapsed()
    );

    // 2. Cooperative cancellation mid-flight.
    let cancel2 = CancelToken::new();
    let trigger = cancel2.clone();
    let handle = thread::spawn(move || {
        thread::sleep(Duration::from_millis(120));
        trigger.cancel();
    });
    let mut sleep_cmd = Command::new("/bin/sh");
    sleep_cmd.args(["-c", "sleep 10"]);
    let t1 = Instant::now();
    let cancel_err = run_with_timeout(
        &mut sleep_cmd,
        None,
        Duration::from_secs(5),
        &cancel2,
        "cancel-script",
    )
    .err()
    .expect("cancelled script must abort");
    handle.join().unwrap();
    assert_eq!(cancel_err.kind, ErrorKind::Cancelled);
    assert!(
        t1.elapsed() < Duration::from_secs(2),
        "cancelled process must terminate promptly, took {:?}",
        t1.elapsed()
    );
}

#[test]
fn capture_temp_dir_cleans_up_on_ok_and_err_paths() {
    fn run_ok() -> PathBuf {
        let temp = CaptureTempDir::new().expect("temp dir");
        let path = temp.path().to_path_buf();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        std::fs::write(temp.capture_png_path(), b"fake-ok").unwrap();
        assert!(temp.capture_png_path().exists());
        path
    }

    fn run_err() -> Result<PathBuf, SnapReadError> {
        let temp = CaptureTempDir::new().expect("temp dir");
        let path = temp.path().to_path_buf();
        std::fs::write(temp.capture_png_path(), b"fake-secret-err").unwrap();
        Err(SnapReadError::cancelled().with_detail(path.display().to_string()))
    }

    let ok_path = run_ok();
    assert!(!ok_path.exists(), "temp dir must be deleted on Ok return");

    let err = run_err().expect_err("returns err");
    let err_path = PathBuf::from(err.detail.expect("detail carries path"));
    assert!(
        !err_path.exists(),
        "temp dir must be deleted on Err return too"
    );
}

#[test]
fn capture_options_and_contract_shapes_match_section_4() {
    // camelCase IPC payload from frontend.
    let camel: CaptureOptions = serde_json::from_str(
        r#"{"lang":"eng+deu","mode":"markdown_table","copyToClipboard":false,"hideWindow":true}"#,
    )
    .expect("deserialize camelCase CaptureOptions");
    assert_eq!(camel.lang.as_deref(), Some("eng+deu"));
    assert_eq!(camel.mode, Some(PostProcessMode::MarkdownTable));
    assert_eq!(camel.copy_to_clipboard, Some(false));
    assert_eq!(camel.hide_window, Some(true));

    // snake_case alias fallback.
    let snake: CaptureOptions = serde_json::from_str(
        r#"{"lang":"eng","mode":"markdown_code","copy_to_clipboard":true,"hide_window":false}"#,
    )
    .expect("deserialize snake_case CaptureOptions");
    assert_eq!(snake.copy_to_clipboard, Some(true));
    assert_eq!(snake.hide_window, Some(false));

    // Verify all 7 PostProcessMode string values.
    let modes = [
        (PostProcessMode::Auto, "\"auto\""),
        (PostProcessMode::Raw, "\"raw\""),
        (PostProcessMode::SingleLine, "\"single_line\""),
        (PostProcessMode::Unwrap, "\"unwrap\""),
        (PostProcessMode::PreserveLayout, "\"preserve_layout\""),
        (PostProcessMode::MarkdownTable, "\"markdown_table\""),
        (PostProcessMode::MarkdownCode, "\"markdown_code\""),
    ];
    for (mode, expected) in modes {
        assert_eq!(serde_json::to_string(&mode).unwrap(), expected);
    }

    // Verify AppSettings & StateEvent JSON keys match contract.
    let settings_json = serde_json::to_value(AppSettings::default()).unwrap();
    for key in [
        "shortcut",
        "shortcut_paused",
        "lang",
        "default_mode",
        "auto_copy",
        "hide_on_capture",
        "preserve_history",
        "history_limit",
        "theme",
        "close_to_tray",
    ] {
        assert!(
            settings_json.get(key).is_some(),
            "missing setting key {key}"
        );
    }

    let state_ev = serde_json::to_value(StateEvent {
        phase: CapturePhase::Recognizing,
        source: CaptureSource::Hotkey,
    })
    .unwrap();
    assert_eq!(state_ev["phase"], "recognizing");
    assert_eq!(state_ev["source"], "hotkey");

    let status_json = serde_json::to_value(ShortcutStatus {
        shortcut: "CommandOrControl+Shift+X".to_string(),
        registered: true,
        error: None,
        wayland_caveat: false,
    })
    .unwrap();
    assert_eq!(status_json["registered"], true);
    assert_eq!(status_json["wayland_caveat"], false);
}
