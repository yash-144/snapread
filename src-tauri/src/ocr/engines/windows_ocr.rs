#[cfg(target_os = "windows")]
use crate::error::{SnapReadError, SnapResult};
#[cfg(target_os = "windows")]
use crate::ocr::lang::map_iso639_to_bcp47;
#[cfg(target_os = "windows")]
use crate::ocr::postprocess::reconstruct_raw_text;
#[cfg(target_os = "windows")]
use crate::ocr::types::{OcrLine, OcrWord, RawOcrOutput};
#[cfg(target_os = "windows")]
use crate::state::CancelToken;
#[cfg(target_os = "windows")]
use std::path::Path;

/// `Windows.Media.Ocr` rejects images exceeding 4096 px on either axis on most builds.
pub const WINDOWS_OCR_MAX_DIM: u32 = 4096;

/// Clamps `[width, height]` to `WINDOWS_OCR_MAX_DIM` preserving aspect ratio.
/// Returns `(target_dims, scale_applied)` where `target = orig * scale_applied`.
pub fn clamp_for_windows_ocr(dims: [u32; 2]) -> ([u32; 2], f32) {
    let [w, h] = dims;
    let max_side = w.max(h);
    if max_side == 0 || max_side <= WINDOWS_OCR_MAX_DIM {
        return (dims, 1.0);
    }
    let scale = WINDOWS_OCR_MAX_DIM as f32 / max_side as f32;
    let nw = ((w as f32 * scale).round() as u32).clamp(1, WINDOWS_OCR_MAX_DIM);
    let nh = ((h as f32 * scale).round() as u32).clamp(1, WINDOWS_OCR_MAX_DIM);
    ([nw, nh], scale)
}

fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F // CJK punctuation
            | 0x3040..=0x309F // Hiragana
            | 0x30A0..=0x30FF // Katakana
            | 0x3400..=0x4DBF // CJK Unified Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0xFF00..=0xFFEF // Halfwidth and Fullwidth Forms
    )
}

/// Fixes `Windows.Media.Ocr`'s habit of inserting ASCII spaces between adjacent CJK glyphs
/// while preserving normal spaces between Latin words and code tokens.
pub fn join_ocr_words_cjk_aware(words: &[&str]) -> String {
    let mut out = String::new();
    for word in words {
        if word.is_empty() {
            continue;
        }
        if let (Some(prev), Some(next)) = (out.chars().last(), word.chars().next()) {
            if !(is_cjk_char(prev) && is_cjk_char(next)) {
                out.push(' ');
            }
        }
        out.push_str(word);
    }
    out
}

#[cfg(target_os = "windows")]
#[derive(Debug, Default)]
pub struct WindowsOcrEngine;

#[cfg(target_os = "windows")]
impl WindowsOcrEngine {
    pub fn new() -> Self {
        Self
    }

    /// Lists BCP-47 tags for installed Windows OCR language packs.
    pub fn available_languages() -> Vec<String> {
        use windows::Media::Ocr::OcrEngine;

        let _ = init_winrt_mta();
        let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for lang in langs {
            if let Ok(tag) = lang.LanguageTag() {
                out.push(tag.to_string());
            }
        }
        out
    }

    /// Runs native offline `Windows.Media.Ocr` via an in-memory WinRT stream (no temp files).
    pub fn recognize_file(
        &self,
        path: &Path,
        decoded: &image::DynamicImage,
        lang: &str,
        cancel: &CancelToken,
    ) -> SnapResult<RawOcrOutput> {
        use image::codecs::png::PngEncoder;
        use image::imageops::FilterType;
        use image::{ColorType, ImageEncoder};
        use std::io::Cursor;
        use windows::Graphics::Imaging::{
            BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, SoftwareBitmap,
        };
        use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

        if cancel.is_cancelled() {
            return Err(SnapReadError::cancelled());
        }

        let _ = init_winrt_mta();

        let orig_dims = [decoded.width(), decoded.height()];
        let (target_dims, scale) = clamp_for_windows_ocr(orig_dims);
        let inv_scale = if scale > 0.0 { 1.0 / scale } else { 1.0 };

        let img_bytes = if target_dims != orig_dims {
            let resized =
                decoded.resize_exact(target_dims[0], target_dims[1], FilterType::Lanczos3);
            let rgba = resized.to_rgba8();
            let mut png = Vec::new();
            PngEncoder::new(Cursor::new(&mut png))
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ColorType::Rgba8.into(),
                )
                .map_err(|err| {
                    SnapReadError::invalid_image("Failed to prepare image for Windows OCR.")
                        .with_detail(err.to_string())
                })?;
            png
        } else {
            std::fs::read(path)
                .map_err(|err| SnapReadError::io("Unable to read image for Windows OCR.", err))?
        };

        let (engine, used_lang) = create_engine_for_lang(lang)?;

        if cancel.is_cancelled() {
            return Err(SnapReadError::cancelled());
        }

        let stream = InMemoryRandomAccessStream::new().map_err(winrt_err("stream init"))?;
        let writer = DataWriter::CreateDataWriter(&stream).map_err(winrt_err("data writer"))?;
        writer
            .WriteBytes(&img_bytes)
            .map_err(winrt_err("write image bytes"))?;
        writer
            .StoreAsync()
            .map_err(winrt_err("store start"))?
            .join()
            .map_err(winrt_err("store finish"))?;
        writer
            .FlushAsync()
            .map_err(winrt_err("flush start"))?
            .join()
            .map_err(winrt_err("flush finish"))?;
        // Detach stream so dropping DataWriter doesn't close our InMemoryRandomAccessStream.
        let _ = writer.DetachStream();
        stream.Seek(0).map_err(winrt_err("seek stream"))?;

        let decoder = BitmapDecoder::CreateAsync(&stream)
            .map_err(winrt_err("bitmap decoder start"))?
            .join()
            .map_err(winrt_err("bitmap decoder finish"))?;
        let raw_bitmap = decoder
            .GetSoftwareBitmapAsync()
            .map_err(winrt_err("software bitmap start"))?
            .join()
            .map_err(winrt_err("software bitmap finish"))?;

        let bitmap = if raw_bitmap
            .BitmapPixelFormat()
            .map_err(winrt_err("pixel format"))?
            != BitmapPixelFormat::Bgra8
        {
            SoftwareBitmap::ConvertWithAlpha(
                &raw_bitmap,
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
            )
            .map_err(winrt_err("convert Bgra8"))?
        } else {
            raw_bitmap
        };

        if cancel.is_cancelled() {
            return Err(SnapReadError::cancelled());
        }

        let result = engine
            .RecognizeAsync(&bitmap)
            .map_err(winrt_err("recognize start"))?
            .join()
            .map_err(winrt_err("recognize finish"))?;

        let ocr_lines = result.Lines().map_err(winrt_err("read lines"))?;
        let mut lines = Vec::new();
        let mut word_count = 0usize;

        for (line_idx, line) in ocr_lines.into_iter().enumerate() {
            let Ok(win_words) = line.Words() else {
                continue;
            };
            let mut words = Vec::new();
            let mut min_top = i32::MAX;
            let mut max_h = 1i32;

            for (w_idx, w) in win_words.into_iter().enumerate() {
                let text = match w.Text() {
                    Ok(t) => t.to_string(),
                    Err(_) => continue,
                };
                if text.trim().is_empty() {
                    continue;
                }
                let rect = match w.BoundingRect() {
                    Ok(r) => r,
                    Err(_) => continue,
                };
                let left = (rect.X * inv_scale).round().max(0.0) as i32;
                let top = (rect.Y * inv_scale).round().max(0.0) as i32;
                let width = (rect.Width * inv_scale).round().max(1.0) as i32;
                let height = (rect.Height * inv_scale).round().max(1.0) as i32;
                min_top = min_top.min(top);
                max_h = max_h.max(height);
                words.push(OcrWord {
                    block_num: 1,
                    par_num: 1,
                    line_num: (line_idx + 1) as u32,
                    word_num: (w_idx + 1) as u32,
                    left,
                    top,
                    width,
                    height,
                    // Windows.Media.Ocr does not expose per-word confidence scores.
                    conf: -1.0,
                    text,
                });
            }

            if !words.is_empty() {
                word_count += words.len();
                lines.push(OcrLine {
                    block_num: 1,
                    par_num: 1,
                    line_num: (line_idx + 1) as u32,
                    top: if min_top == i32::MAX { 0 } else { min_top },
                    height: max_h,
                    words,
                });
            }
        }

        if lines.is_empty() {
            return Err(SnapReadError::empty_ocr_result());
        }

        // Preserve column spacing via line coordinates, with CJK-aware joining for plain single-line text.
        let mut raw_lines = Vec::with_capacity(lines.len());
        let has_cjk = lines
            .iter()
            .flat_map(|l| l.words.iter())
            .any(|w| w.text.chars().any(is_cjk_char));
        let raw_text = if has_cjk {
            for line in &lines {
                let refs: Vec<&str> = line.words.iter().map(|w| w.text.as_str()).collect();
                raw_lines.push(join_ocr_words_cjk_aware(&refs));
            }
            raw_lines.join("\n")
        } else {
            reconstruct_raw_text(&lines)
        };

        let mut warnings = Vec::new();
        if target_dims != orig_dims {
            warnings.push(format!(
                "Downscaled capture from {}x{} to {}x{} for Windows OCR 4096px limit.",
                orig_dims[0], orig_dims[1], target_dims[0], target_dims[1]
            ));
        }

        Ok(RawOcrOutput {
            engine: "windows-ocr".to_string(),
            languages: used_lang,
            raw_text,
            lines,
            words: word_count,
            mean_confidence: None,
            was_inverted: false,
            psm_used: 0,
            dims: orig_dims,
            warnings,
        })
    }
}

#[cfg(target_os = "windows")]
fn init_winrt_mta() -> windows::core::Result<()> {
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
    // Safe to call repeatedly; RPC_E_CHANGED_MODE (0x80010106) means thread is already STA/initialized.
    unsafe {
        match RoInitialize(RO_INIT_MULTITHREADED) {
            Ok(()) => Ok(()),
            Err(err) if err.code().0 == -2147417850 => Ok(()),
            Err(err) => Err(err),
        }
    }
}

#[cfg(target_os = "windows")]
fn create_engine_for_lang(lang: &str) -> SnapResult<(windows::Media::Ocr::OcrEngine, String)> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Media::Ocr::OcrEngine;

    let trimmed = lang.trim();
    if trimmed.is_empty() || trimmed == "auto" {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|err| {
            SnapReadError::missing_language_pack(
                "No Windows OCR language pack is available for your user profile.",
                "Install a language pack in Windows Settings > Time & language > Language & region.",
            )
            .with_detail(err.to_string())
        })?;
        let tag = engine
            .RecognizerLanguage()
            .and_then(|l| l.LanguageTag())
            .map(|t| t.to_string())
            .unwrap_or_else(|_| "auto".to_string());
        return Ok((engine, tag));
    }

    let mapped = map_iso639_to_bcp47(trimmed);
    for tag in &mapped {
        if let Ok(win_lang) = Language::CreateLanguage(&HSTRING::from(tag.as_str())) {
            if OcrEngine::IsLanguageSupported(&win_lang).unwrap_or(false) {
                if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&win_lang) {
                    return Ok((engine, tag.clone()));
                }
            }
        }
    }

    Err(SnapReadError::missing_language_pack(
        format!("Windows OCR language pack for \"{trimmed}\" is not installed."),
        "Install it in Windows Settings > Time & language > Language & region, or install Tesseract.",
    ))
}

#[cfg(target_os = "windows")]
fn winrt_err(stage: &'static str) -> impl FnOnce(windows::core::Error) -> SnapReadError {
    move |err| {
        SnapReadError::ocr_failed(format!("Windows OCR failed during {stage}."))
            .with_detail(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_dimensions_to_windows_4096_limit() {
        assert_eq!(clamp_for_windows_ocr([1920, 1080]), ([1920, 1080], 1.0));
        assert_eq!(clamp_for_windows_ocr([4096, 2000]), ([4096, 2000], 1.0));
        let (dims, scale) = clamp_for_windows_ocr([8192, 2048]);
        assert_eq!(dims, [4096, 1024]);
        assert!((scale - 0.5).abs() < 0.001);
        let (tall, tall_scale) = clamp_for_windows_ocr([1000, 5000]);
        assert_eq!(tall[1], 4096);
        assert!(tall[0] < 1000 && tall_scale < 1.0);
    }

    #[test]
    fn joins_cjk_words_without_extra_spaces_but_keeps_latin_spaces() {
        assert_eq!(
            join_ocr_words_cjk_aware(&["你", "好", "世", "界"]),
            "你好世界"
        );
        assert_eq!(
            join_ocr_words_cjk_aware(&["Hello", "World", "2026"]),
            "Hello World 2026"
        );
        assert_eq!(
            join_ocr_words_cjk_aware(&["使", "用", "SnapRead", "OCR"]),
            "使用 SnapRead OCR"
        );
    }
}
