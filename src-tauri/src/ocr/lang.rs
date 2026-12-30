use crate::error::{ErrorKind, SnapReadError, SnapResult};
use log::warn;

/// Validates a Tesseract language specification such as `"eng"` or `"eng+deu+jpn"`.
/// Empty or whitespace-only inputs resolve to `"eng"`.
pub fn validate_lang(input: &str) -> SnapResult<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok("eng".to_string());
    }

    // Strict equivalent of `^[A-Za-z0-9_]+(\+[A-Za-z0-9_]+)*$`.
    let parts: Vec<&str> = trimmed.split('+').collect();
    for part in &parts {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(SnapReadError::new(
                ErrorKind::MissingLanguagePack,
                format!("Invalid OCR language code: \"{trimmed}\"."),
            )
            .with_detail("Expected format like \"eng\" or \"eng+deu\"."));
        }
    }

    Ok(parts.join("+"))
}

/// Resolves the initial OCR language from environment variables, deprecating `READMYSCREEN_OCR_LANG`.
pub fn resolve_lang_from_env() -> (String, Option<String>) {
    if let Ok(val) = std::env::var("SNAPREAD_OCR_LANG") {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return match validate_lang(trimmed) {
                Ok(lang) => (lang, None),
                Err(err) => (
                    "eng".to_string(),
                    Some(format!(
                        "Ignoring invalid SNAPREAD_OCR_LANG ({}); falling back to \"eng\".",
                        err.message
                    )),
                ),
            };
        }
    }

    if let Ok(legacy) = std::env::var("READMYSCREEN_OCR_LANG") {
        let trimmed = legacy.trim();
        if !trimmed.is_empty() {
            warn!("READMYSCREEN_OCR_LANG is deprecated; use SNAPREAD_OCR_LANG instead.");
            return match validate_lang(trimmed) {
                Ok(lang) => (
                    lang,
                    Some("READMYSCREEN_OCR_LANG is deprecated; set SNAPREAD_OCR_LANG instead.".to_string()),
                ),
                Err(err) => (
                    "eng".to_string(),
                    Some(format!(
                        "Ignoring invalid deprecated READMYSCREEN_OCR_LANG ({}); falling back to \"eng\".",
                        err.message
                    )),
                ),
            };
        }
    }

    ("eng".to_string(), None)
}

/// Maps SnapRead / Tesseract ISO-639-3 tags (`eng+deu`) into BCP-47 tags (`en-US`, `de-DE`)
/// used by native OS engines (macOS Vision and Windows.Media.Ocr).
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

/// Verifies every `+`-separated language pack in `spec` is present in `installed`.
pub fn missing_languages(spec: &str, installed: &[String]) -> Vec<String> {
    spec.split('+')
        .filter(|code| !installed.iter().any(|inst| inst == code))
        .map(ToOwned::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_language_specs() {
        assert_eq!(validate_lang("").unwrap(), "eng");
        assert_eq!(validate_lang("   ").unwrap(), "eng");
        assert_eq!(validate_lang("eng").unwrap(), "eng");
        assert_eq!(validate_lang("eng+deu+chi_sim").unwrap(), "eng+deu+chi_sim");
        assert_eq!(validate_lang("  eng+fra  ").unwrap(), "eng+fra");

        assert!(validate_lang("-c foo").is_err());
        assert!(validate_lang("eng+").is_err());
        assert!(validate_lang("+eng").is_err());
        assert!(validate_lang("eng++deu").is_err());
        assert!(validate_lang("../eng").is_err());
        assert!(validate_lang("eng;rm -rf /").is_err());
    }

    #[test]
    fn finds_missing_languages() {
        let installed = vec!["eng".to_string(), "osd".to_string()];
        assert!(missing_languages("eng", &installed).is_empty());
        assert_eq!(
            missing_languages("eng+deu+jpn", &installed),
            vec!["deu".to_string(), "jpn".to_string()]
        );
    }
}
