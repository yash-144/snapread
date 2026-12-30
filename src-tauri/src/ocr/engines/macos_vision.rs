use crate::error::{SnapReadError, SnapResult};
use crate::ocr::postprocess::reconstruct_raw_text;
use crate::ocr::types::{OcrLine, OcrWord, PostProcessMode, RawOcrOutput};
use crate::state::CancelToken;
use objc2::rc::autoreleasepool;
use objc2::runtime::ProtocolObject;
use objc2::AnyThread;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSObjectProtocol, NSString};
use objc2_vision::{
    VNImageOption, VNImageRequestHandler, VNRecognizeTextRequest, VNRecognizeTextRequestRevision3,
    VNRequest, VNRequestTextRecognitionLevel,
};
use std::path::Path;

#[derive(Debug, Default)]
pub struct MacOsVisionEngine;

impl MacOsVisionEngine {
    pub fn new() -> Self {
        Self
    }

    pub fn is_available() -> bool {
        true
    }

    /// Queries macOS Vision for all supported BCP-47 recognition languages on this OS version.
    pub fn supported_languages() -> Vec<String> {
        autoreleasepool(|_| {
            let req = VNRecognizeTextRequest::new();
            unsafe {
                req.setRevision(VNRecognizeTextRequestRevision3);
                req.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
                let Ok(arr) = req.supportedRecognitionLanguagesAndReturnError() else {
                    return Vec::new();
                };
                (0..arr.count())
                    .map(|i| arr.objectAtIndex(i).to_string())
                    .collect()
            }
        })
    }

    /// Runs native offline Apple Vision OCR directly on raw full-color image bytes.
    /// Preserves color contrast for syntax-highlighted dark-mode code and supports wide Unicode scripts.
    pub fn recognize_image_bytes(
        &self,
        bytes: &[u8],
        orig_dims: [u32; 2],
        lang: &str,
        mode: PostProcessMode,
        cancel: &CancelToken,
    ) -> SnapResult<RawOcrOutput> {
        if cancel.is_cancelled() {
            return Err(SnapReadError::cancelled());
        }
        if bytes.is_empty() {
            return Err(SnapReadError::invalid_image("Image buffer is empty."));
        }

        let img_w = orig_dims[0].max(1) as f64;
        let img_h = orig_dims[1].max(1) as f64;

        let uses_lang_correction = matches!(mode, PostProcessMode::Unwrap);
        let mapped_langs = map_iso639_to_bcp47(lang);
        if !lang.trim().is_empty() && lang.trim() != "auto" && mapped_langs.is_empty() {
            return Err(SnapReadError::missing_language_pack(
                format!("Unsupported OCR language code for Apple Vision: \"{lang}\"."),
                "Use an ISO language code such as eng, deu, fra, jpn, chi_sim, or auto.",
            ));
        }

        let (raw_lines, conf_sum, conf_count, used_langs) = autoreleasepool(|_| {
            let request = VNRecognizeTextRequest::new();
            unsafe {
                request.setRevision(VNRecognizeTextRequestRevision3);
            }
            request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
            request.setUsesLanguageCorrection(uses_lang_correction);
            request.setAutomaticallyDetectsLanguage(true);

            let used_langs_label = if !mapped_langs.is_empty() {
                let ns_strings: Vec<_> =
                    mapped_langs.iter().map(|s| NSString::from_str(s)).collect();
                let refs: Vec<&NSString> = ns_strings.iter().map(|s| s.as_ref()).collect();
                let lang_arr = NSArray::from_slice(&refs);
                request.setRecognitionLanguages(&lang_arr);
                mapped_langs.join("+")
            } else {
                "auto".to_string()
            };

            let ns_data = unsafe {
                NSData::initWithBytes_length(NSData::alloc(), bytes.as_ptr().cast(), bytes.len())
            };
            let options: objc2::rc::Retained<
                NSDictionary<VNImageOption, objc2::runtime::AnyObject>,
            > = NSDictionary::new();
            let handler = VNImageRequestHandler::initWithData_options(
                VNImageRequestHandler::alloc(),
                &ns_data,
                &options,
            );

            let req_super: &VNRequest = request.as_ref();
            let req_array = NSArray::from_slice(&[req_super]);

            if cancel.is_cancelled() {
                return Err(SnapReadError::cancelled());
            }

            handler.performRequests_error(&req_array).map_err(|err| {
                SnapReadError::ocr_failed("Apple Vision OCR failed.")
                    .with_detail(err.localizedDescription().to_string())
            })?;

            let Some(observations) = request.results() else {
                return Ok((Vec::new(), 0.0f64, 0u64, used_langs_label));
            };

            let mut items: Vec<(i32, i32, i32, i32, f32, String)> = Vec::new();
            let mut sum = 0.0f64;
            let mut count = 0u64;

            for i in 0..observations.count() {
                let obs = observations.objectAtIndex(i);
                let candidates = obs.topCandidates(1);
                if candidates.count() == 0 {
                    continue;
                }
                let best = candidates.objectAtIndex(0);
                let text = best.string().to_string();
                if text.trim().is_empty() {
                    continue;
                }
                let conf = best.confidence() * 100.0;
                // Vision bounding boxes are normalized [0,1] with bottom-left origin.
                let bb = unsafe { obs.boundingBox() };
                let left = (bb.origin.x * img_w).round().max(0.0) as i32;
                let width = (bb.size.width * img_w).round().max(1.0) as i32;
                let height = (bb.size.height * img_h).round().max(1.0) as i32;
                let top = ((1.0 - bb.origin.y - bb.size.height) * img_h)
                    .round()
                    .max(0.0) as i32;

                sum += f64::from(conf);
                count += 1;
                items.push((left, top, width, height, conf, text));
            }

            Ok((items, sum, count, used_langs_label))
        })?;

        if raw_lines.is_empty() {
            return Err(SnapReadError::empty_ocr_result());
        }

        // Group Vision line observations sharing the same horizontal band (handles multi-column/inline spans).
        let lines = group_vision_observations(raw_lines);
        let word_count: usize = lines
            .iter()
            .flat_map(|l| l.words.iter())
            .map(|w| w.text.split_whitespace().count())
            .sum();
        let raw_text = reconstruct_raw_text(&lines);
        let mean_confidence = (conf_count > 0).then(|| (conf_sum / conf_count as f64) as f32);

        Ok(RawOcrOutput {
            engine: "apple-vision".to_string(),
            languages: used_langs,
            raw_text,
            lines,
            words: word_count,
            mean_confidence,
            was_inverted: false,
            psm_used: 0,
            dims: orig_dims,
            warnings: Vec::new(),
        })
    }

    pub fn recognize_file(
        &self,
        path: &Path,
        orig_dims: [u32; 2],
        lang: &str,
        mode: PostProcessMode,
        cancel: &CancelToken,
    ) -> SnapResult<RawOcrOutput> {
        let bytes = std::fs::read(path)
            .map_err(|err| SnapReadError::io("Unable to read image for Apple Vision OCR.", err))?;
        self.recognize_image_bytes(&bytes, orig_dims, lang, mode, cancel)
    }
}

type VisionSpan = (i32, i32, i32, i32, f32, String);

fn group_vision_observations(mut items: Vec<VisionSpan>) -> Vec<OcrLine> {
    items.sort_by_key(|item| (item.1, item.0));
    let mut rows: Vec<Vec<VisionSpan>> = Vec::new();

    for item in items {
        let cy = item.1 as f32 + item.3 as f32 * 0.5;
        let mut placed = false;
        for row in &mut rows {
            let ref_top = row[0].1 as f32;
            let ref_h = row[0].3.max(1) as f32;
            let ref_cy = ref_top + ref_h * 0.5;
            let tol = ref_h.min(item.3.max(1) as f32) * 0.55;
            if (cy - ref_cy).abs() <= tol {
                row.push(item.clone());
                placed = true;
                break;
            }
        }
        if !placed {
            rows.push(vec![item]);
        }
    }

    rows.into_iter()
        .enumerate()
        .map(|(line_idx, mut row)| {
            row.sort_by_key(|item| item.0);
            let top = row.iter().map(|i| i.1).min().unwrap_or(0);
            let height = row.iter().map(|i| i.3).max().unwrap_or(1);
            let words = row
                .into_iter()
                .enumerate()
                .map(|(w_idx, (left, top, width, height, conf, text))| OcrWord {
                    block_num: 1,
                    par_num: 1,
                    line_num: (line_idx + 1) as u32,
                    word_num: (w_idx + 1) as u32,
                    left,
                    top,
                    width,
                    height,
                    conf,
                    text,
                })
                .collect();
            OcrLine {
                block_num: 1,
                par_num: 1,
                line_num: (line_idx + 1) as u32,
                top,
                height,
                words,
            }
        })
        .collect()
}

/// Maps SnapRead / Tesseract ISO-639-3 tags (`eng+deu`) into Apple Vision BCP-47 tags.
/// Leaves empty on invalid/unknown tokens so `automaticallyDetectsLanguage` handles them gracefully.
pub fn map_iso639_to_bcp47(lang: &str) -> Vec<String> {
    let mut out = Vec::new();
    for code in lang.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let mapped = match code {
            "eng" => "en-US",
            "deu" => "de-DE",
            "fra" => "fr-FR",
            "spa" => "es-ES",
            "ita" => "it-IT",
            "por" => "pt-BR",
            "nld" => "nl-NL",
            "pol" => "pl-PL",
            "rus" => "ru-RU",
            "ukr" => "uk-UA",
            "jpn" => "ja-JP",
            "kor" => "ko-KR",
            "chi_sim" => "zh-Hans",
            "chi_tra" => "zh-Hant",
            "ara" => "ar-SA",
            "hin" => "hi-IN",
            "tur" => "tr-TR",
            "vie" => "vi-VN",
            "tha" => "th-TH",
            "swe" => "sv-SE",
            "nor" => "nb-NO",
            "dan" => "da-DK",
            "fin" => "fi-FI",
            "ces" => "cs-CZ",
            "ron" => "ro-RO",
            "ell" => "el-GR",
            "heb" => "he-IL",
            "ind" => "id-ID",
            "cat" => "ca-ES",
            other if other.contains('-') => other,
            _ => continue,
        };
        if !out.iter().any(|existing| existing == mapped) {
            out.push(mapped.to_string());
        }
    }
    out
}

// Keep unused imports silent if trait check optimizes them away.
#[allow(dead_code)]
fn _assert_protocol_object(_: &ProtocolObject<dyn NSObjectProtocol>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_tesseract_langs_to_bcp47() {
        assert_eq!(
            map_iso639_to_bcp47("eng+deu+chi_sim"),
            vec!["en-US", "de-DE", "zh-Hans"]
        );
        assert_eq!(map_iso639_to_bcp47("fr-FR"), vec!["fr-FR"]);
        assert!(map_iso639_to_bcp47("unknown").is_empty());
    }
}
