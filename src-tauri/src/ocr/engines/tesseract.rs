use crate::capture::process::run_with_timeout;
use crate::error::{ErrorKind, SnapReadError, SnapResult};
use crate::ocr::engine::{OcrEngine, OcrRequest};
use crate::ocr::lang::{missing_languages, validate_lang};
use crate::ocr::postprocess::{group_words_into_lines, reconstruct_raw_text};
use crate::ocr::preprocess::PreprocessedImage;
use crate::ocr::types::{OcrWord, RawOcrOutput};
use crate::state::CancelToken;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const OCR_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Default)]
pub struct TesseractEngine;

impl TesseractEngine {
    pub fn new() -> Self {
        Self
    }

    pub fn install_hint() -> String {
        #[cfg(target_os = "macos")]
        {
            "brew install tesseract".to_string()
        }
        #[cfg(target_os = "windows")]
        {
            "winget install UB-Mannheim.TesseractOCR".to_string()
        }
        #[cfg(target_os = "linux")]
        {
            if which::which("pacman").is_ok() {
                "sudo pacman -S tesseract tesseract-data-eng".to_string()
            } else if which::which("dnf").is_ok() {
                "sudo dnf install tesseract tesseract-langpack-eng".to_string()
            } else if which::which("apt-get").is_ok() {
                "sudo apt-get install -y tesseract-ocr tesseract-ocr-eng".to_string()
            } else {
                "Install Tesseract OCR and ensure it is available in PATH.".to_string()
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            "Install Tesseract OCR and ensure it is available in PATH.".to_string()
        }
    }

    pub fn lang_install_hint(missing: &[String]) -> String {
        let joined = missing.join(", ");
        #[cfg(target_os = "macos")]
        {
            format!("Missing tessdata for [{joined}]. Run: brew install tesseract-lang")
        }
        #[cfg(target_os = "linux")]
        {
            if which::which("apt-get").is_ok() {
                let pkgs: Vec<String> = missing
                    .iter()
                    .map(|c| format!("tesseract-ocr-{c}"))
                    .collect();
                format!("sudo apt-get install -y {}", pkgs.join(" "))
            } else if which::which("pacman").is_ok() {
                let pkgs: Vec<String> = missing
                    .iter()
                    .map(|c| format!("tesseract-data-{c}"))
                    .collect();
                format!("sudo pacman -S {}", pkgs.join(" "))
            } else if which::which("dnf").is_ok() {
                let pkgs: Vec<String> = missing
                    .iter()
                    .map(|c| format!("tesseract-langpack-{c}"))
                    .collect();
                format!("sudo dnf install {}", pkgs.join(" "))
            } else {
                format!("Install Tesseract language data for: {joined}")
            }
        }
        #[cfg(target_os = "windows")]
        {
            format!(
                "Re-run the Tesseract installer and select language data for: {joined} (or place .traineddata files in C:\\Program Files\\Tesseract-OCR\\tessdata)."
            )
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            format!("Install Tesseract language data for: {joined}")
        }
    }

    pub fn find_binary() -> Option<PathBuf> {
        if let Ok(path) = which::which("tesseract") {
            return Some(path);
        }

        let fallbacks: &[&str] = &[
            #[cfg(target_os = "macos")]
            "/opt/homebrew/bin/tesseract",
            #[cfg(target_os = "macos")]
            "/usr/local/bin/tesseract",
            #[cfg(target_os = "windows")]
            r"C:\Program Files\Tesseract-OCR\tesseract.exe",
            #[cfg(target_os = "windows")]
            r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe",
        ];

        for candidate in fallbacks {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
        None
    }

    fn run_once(
        bin: &Path,
        pgm_bytes: &[u8],
        image: &PreprocessedImage,
        lang: &str,
        psm: u8,
        was_inverted: bool,
        cancel: &CancelToken,
    ) -> SnapResult<RawOcrOutput> {
        let mut cmd = Command::new(bin);
        cmd.env("OMP_THREAD_LIMIT", "1").args([
            "stdin",
            "stdout",
            "--oem",
            "1",
            "--psm",
            &psm.to_string(),
            "--dpi",
            &image.dpi.to_string(),
            "-l",
            lang,
            "-c",
            "preserve_interword_spaces=1",
            "-c",
            "tessedit_create_tsv=1",
        ]);

        let output = run_with_timeout(&mut cmd, Some(pgm_bytes), OCR_TIMEOUT, cancel, "tesseract")
            .map_err(|err| match err.kind {
                ErrorKind::CaptureFailed => {
                    SnapReadError::ocr_failed("Failed to launch Tesseract OCR.")
                        .with_detail(err.detail.unwrap_or(err.message))
                        .with_install_hint(Self::install_hint())
                }
                _ => err,
            })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let lower = stderr.to_ascii_lowercase();
            if lower.contains("failed loading language")
                || lower.contains("error opening data file")
            {
                return Err(SnapReadError::missing_language_pack(
                    format!("Tesseract language pack \"{lang}\" is missing."),
                    Self::lang_install_hint(
                        &lang.split('+').map(ToOwned::to_owned).collect::<Vec<_>>(),
                    ),
                )
                .with_detail(stderr));
            }
            return Err(
                SnapReadError::ocr_failed("Tesseract OCR exited with an error.")
                    .with_detail(stderr),
            );
        }

        let tsv = String::from_utf8(output.stdout).map_err(|err| {
            SnapReadError::ocr_failed("Tesseract returned invalid UTF-8.")
                .with_detail(err.to_string())
        })?;

        let (words_vec, mean_confidence) = parse_tsv_words(&tsv, image);
        let word_count = words_vec.len();
        let lines = group_words_into_lines(words_vec);
        let raw_text = reconstruct_raw_text(&lines);

        Ok(RawOcrOutput {
            engine: "tesseract".to_string(),
            languages: lang.to_string(),
            raw_text,
            lines,
            words: word_count,
            mean_confidence,
            was_inverted,
            psm_used: psm,
            dims: image.orig_dims,
            warnings: Vec::new(),
        })
    }
}

impl OcrEngine for TesseractEngine {
    fn name(&self) -> &'static str {
        "tesseract"
    }

    fn binary_path(&self) -> Option<PathBuf> {
        Self::find_binary()
    }

    fn version(&self) -> Option<String> {
        let bin = Self::find_binary()?;
        let cancel = CancelToken::new();
        let mut cmd = Command::new(bin);
        cmd.arg("--version");
        let out = run_with_timeout(
            &mut cmd,
            None,
            Duration::from_secs(3),
            &cancel,
            "tesseract --version",
        )
        .ok()?;
        let combined = if out.stdout.is_empty() {
            String::from_utf8_lossy(&out.stderr).into_owned()
        } else {
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        combined
            .lines()
            .next()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn list_languages(&self) -> SnapResult<Vec<String>> {
        let bin = Self::find_binary().ok_or_else(|| {
            SnapReadError::missing_ocr_engine("Tesseract OCR was not found.", Self::install_hint())
        })?;
        let cancel = CancelToken::new();
        let mut cmd = Command::new(bin);
        cmd.arg("--list-langs");
        let out = run_with_timeout(
            &mut cmd,
            None,
            Duration::from_secs(5),
            &cancel,
            "tesseract --list-langs",
        )?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let text = if stdout.contains('\n') {
            stdout
        } else {
            stderr
        };
        let mut langs = parse_list_langs(&text);
        langs.sort();
        langs.dedup();
        Ok(langs)
    }

    fn recognize(&self, request: OcrRequest<'_>) -> SnapResult<RawOcrOutput> {
        let bin = Self::find_binary().ok_or_else(|| {
            SnapReadError::missing_ocr_engine("Tesseract OCR was not found.", Self::install_hint())
        })?;

        let validated_lang = validate_lang(request.lang)?;
        if let Ok(installed) = self.list_languages() {
            if !installed.is_empty() {
                let missing = missing_languages(&validated_lang, &installed);
                if !missing.is_empty() {
                    return Err(SnapReadError::missing_language_pack(
                        format!(
                            "Missing Tesseract language pack{}: {}.",
                            if missing.len() == 1 { "" } else { "s" },
                            missing.join(", ")
                        ),
                        Self::lang_install_hint(&missing),
                    ));
                }
            }
        }

        if request.image.is_blank {
            return Err(SnapReadError::empty_ocr_result());
        }

        let primary_psm = request.psm_override.unwrap_or(6);
        let pgm = request.image.encode_pgm_p5();
        let mut best = Self::run_once(
            &bin,
            &pgm,
            request.image,
            &validated_lang,
            primary_psm,
            request.image.was_inverted,
            request.cancel,
        )?;

        // Bounded single retry when empty or low confidence.
        let needs_retry = best.words == 0 || best.mean_confidence.unwrap_or(0.0) < 55.0;
        if needs_retry && !request.cancel.is_cancelled() {
            let alt_psm = if primary_psm == 6 { 11 } else { 6 };
            let candidate = if best.words == 0 {
                // First try inverted polarity on same PSM; dark-mode edge cases can flip borderline.
                let inv_pgm = request.image.encode_pgm_p5_inverted();
                Self::run_once(
                    &bin,
                    &inv_pgm,
                    request.image,
                    &validated_lang,
                    primary_psm,
                    !request.image.was_inverted,
                    request.cancel,
                )
            } else {
                Self::run_once(
                    &bin,
                    &pgm,
                    request.image,
                    &validated_lang,
                    alt_psm,
                    request.image.was_inverted,
                    request.cancel,
                )
            };

            if let Ok(retry_out) = candidate {
                if score_output(&retry_out) > score_output(&best) {
                    best = retry_out;
                }
            }
        }

        if request.image.used_chromatic_fallback {
            best.warnings.push(
                "Low luminance contrast detected; used chromatic RGB-distance enhancement."
                    .to_string(),
            );
        }
        if let Some(conf) = best.mean_confidence {
            if conf < 55.0 && best.words > 0 {
                best.warnings.push(format!(
                    "Low recognition confidence ({conf:.0}%). Try a tighter crop or larger zoom."
                ));
            }
        }

        Ok(best)
    }
}

fn score_output(out: &RawOcrOutput) -> f32 {
    if out.words == 0 {
        return 0.0;
    }
    let conf = out.mean_confidence.unwrap_or(0.0);
    conf + (out.words.min(50) as f32) * 0.5
}

pub fn parse_list_langs(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.starts_with("List of available languages")
                && line.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
        .map(ToOwned::to_owned)
        .collect()
}

/// Parses Tesseract TSV output and unpads bounding boxes back into original image space.
pub fn parse_tsv_words(tsv: &str, image: &PreprocessedImage) -> (Vec<OcrWord>, Option<f32>) {
    let mut words = Vec::new();
    let mut conf_sum = 0.0f64;
    let mut conf_count = 0u64;

    for (line_idx, line) in tsv.lines().enumerate() {
        if line_idx == 0 && line.starts_with("level\t") {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        // Level 5 == word.
        if cols[0] != "5" {
            continue;
        }
        let text = cols[11..].join("\t");
        if text.trim().is_empty() {
            continue;
        }
        let conf = cols[10].parse::<f32>().unwrap_or(-1.0);
        if conf < 0.0 {
            continue;
        }

        let block_num = cols[2].parse::<u32>().unwrap_or(0);
        let par_num = cols[3].parse::<u32>().unwrap_or(0);
        let line_num = cols[4].parse::<u32>().unwrap_or(0);
        let word_num = cols[5].parse::<u32>().unwrap_or(0);
        let left = cols[6].parse::<i32>().unwrap_or(0);
        let top = cols[7].parse::<i32>().unwrap_or(0);
        let width = cols[8].parse::<i32>().unwrap_or(0);
        let height = cols[9].parse::<i32>().unwrap_or(0);

        let (ux, uy, uw, uh) = image.unpad_bbox(left, top, width, height);
        conf_sum += f64::from(conf);
        conf_count += 1;

        words.push(OcrWord {
            block_num,
            par_num,
            line_num,
            word_num,
            left: ux,
            top: uy,
            width: uw,
            height: uh,
            conf,
            text,
        });
    }

    let mean_conf = (conf_count > 0).then_some((conf_sum / conf_count as f64) as f32);
    (words, mean_conf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GrayImage;

    fn dummy_prep() -> PreprocessedImage {
        PreprocessedImage {
            orig_dims: [200, 100],
            padded_dims: [428, 228],
            scale: 2.0,
            pad_px: 14,
            dpi: 164,
            was_inverted: false,
            used_chromatic_fallback: false,
            is_blank: false,
            estimated_line_height_px: Some(16.0),
            luma: GrayImage::from_pixel(2, 2, image::Luma([255])),
        }
    }

    #[test]
    fn parses_tsv_and_unpads_bboxes() {
        let tsv = "\
level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
1\t1\t0\t0\t0\t0\t0\t0\t428\t228\t-1\t
4\t1\t1\t1\t1\t0\t34\t24\t120\t30\t-1\t
5\t1\t1\t1\t1\t1\t34\t24\t60\t30\t96.5\tHello
5\t1\t1\t1\t1\t2\t114\t24\t40\t30\t91.5\tRust
5\t1\t1\t1\t1\t3\t160\t24\t10\t30\t-1\t 
";
        let (words, mean) = parse_tsv_words(tsv, &dummy_prep());
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Hello");
        assert_eq!(
            (words[0].left, words[0].top, words[0].width, words[0].height),
            (10, 5, 30, 15)
        );
        assert_eq!(words[1].text, "Rust");
        assert_eq!((words[1].left, words[1].top), (50, 5));
        assert!((mean.unwrap() - 94.0).abs() < 0.01);
    }

    #[test]
    fn parses_list_langs_output() {
        let sample =
            "List of available languages in \"/opt/homebrew/share/tessdata/\" (2):\neng\nosd\n";
        assert_eq!(parse_list_langs(sample), vec!["eng", "osd"]);
    }

    #[test]
    fn real_tesseract_round_trip_if_installed() {
        let engine = TesseractEngine::new();
        let Some(_bin) = engine.binary_path() else {
            return;
        };
        let langs = engine.list_languages().expect("list langs");
        assert!(!langs.is_empty());

        // Render a crisp high-contrast synthetic "L I" bitmap (Wait: simple white canvas verifies TSV invocation).
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            180,
            60,
            image::Rgb([255, 255, 255]),
        ));
        let prep = crate::ocr::preprocess::preprocess_dynamic_image(&img).unwrap();
        assert!(prep.is_blank);

        // Non-blank synthetic black block image exercises real `tesseract stdin stdout ... tessedit_create_tsv=1`.
        let mut rgb = image::RgbImage::from_pixel(220, 80, image::Rgb([255, 255, 255]));
        // Draw crisp block letter "T"
        for x in 40..90 {
            for y in 20..28 {
                rgb.put_pixel(x, y, image::Rgb([0, 0, 0]));
            }
        }
        for x in 61..69 {
            for y in 28..62 {
                rgb.put_pixel(x, y, image::Rgb([0, 0, 0]));
            }
        }
        let prep2 =
            crate::ocr::preprocess::preprocess_dynamic_image(&image::DynamicImage::ImageRgb8(rgb))
                .unwrap();
        let cancel = CancelToken::new();
        let out = engine
            .recognize(OcrRequest {
                image: &prep2,
                lang: "eng",
                psm_override: Some(10),
                cancel: &cancel,
            })
            .expect("tesseract execution should succeed");
        assert_eq!(out.engine, "tesseract");
    }
}
