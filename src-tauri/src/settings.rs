use crate::error::{SnapReadError, SnapResult};
use crate::ocr::lang::{resolve_lang_from_env, validate_lang};
use crate::ocr::types::PostProcessMode;
use crate::shortcut::{default_shortcut, ShortcutStatus};
use log::warn;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const SETTINGS_VERSION: u32 = 1;
const MAX_HISTORY_LIMIT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub shortcut: String,
    pub shortcut_paused: bool,
    pub lang: String,
    pub default_mode: PostProcessMode,
    pub auto_copy: bool,
    pub hide_on_capture: bool,
    pub preserve_history: bool,
    pub history_limit: usize,
    pub theme: ThemeMode,
    pub close_to_tray: bool,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub shortcut_status: Option<ShortcutStatus>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            shortcut: default_shortcut().to_string(),
            shortcut_paused: false,
            lang: "eng".to_string(),
            default_mode: PostProcessMode::Auto,
            auto_copy: true,
            hide_on_capture: true,
            preserve_history: true,
            history_limit: 25,
            theme: ThemeMode::System,
            close_to_tray: true,
            shortcut_status: None,
        }
    }
}

impl AppSettings {
    pub fn with_shortcut_status(mut self, status: ShortcutStatus) -> Self {
        self.shortcut_status = Some(status);
        self
    }

    pub fn sanitized(mut self) -> Self {
        if self.shortcut.trim().is_empty() {
            self.shortcut = default_shortcut().to_string();
        } else {
            self.shortcut = self.shortcut.trim().to_string();
        }
        self.lang = validate_lang(&self.lang).unwrap_or_else(|_| "eng".to_string());
        self.history_limit = self.history_limit.min(MAX_HISTORY_LIMIT);
        self.shortcut_status = None;
        self
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PartialAppSettings {
    pub shortcut: Option<String>,
    pub shortcut_paused: Option<bool>,
    pub lang: Option<String>,
    pub default_mode: Option<PostProcessMode>,
    pub auto_copy: Option<bool>,
    pub hide_on_capture: Option<bool>,
    pub preserve_history: Option<bool>,
    pub history_limit: Option<usize>,
    pub theme: Option<ThemeMode>,
    pub close_to_tray: Option<bool>,
}

impl PartialAppSettings {
    pub fn apply_to(&self, base: &AppSettings) -> SnapResult<AppSettings> {
        let mut next = base.clone();
        if let Some(ref shortcut) = self.shortcut {
            let trimmed = shortcut.trim();
            if trimmed.is_empty() {
                return Err(SnapReadError::shortcut_invalid("Shortcut cannot be empty."));
            }
            next.shortcut = trimmed.to_string();
        }
        if let Some(paused) = self.shortcut_paused {
            next.shortcut_paused = paused;
        }
        if let Some(ref lang) = self.lang {
            next.lang = validate_lang(lang)?;
        }
        if let Some(mode) = self.default_mode {
            next.default_mode = mode;
        }
        if let Some(auto_copy) = self.auto_copy {
            next.auto_copy = auto_copy;
        }
        if let Some(hide) = self.hide_on_capture {
            next.hide_on_capture = hide;
        }
        if let Some(preserve) = self.preserve_history {
            next.preserve_history = preserve;
        }
        if let Some(limit) = self.history_limit {
            next.history_limit = limit.min(MAX_HISTORY_LIMIT);
        }
        if let Some(theme) = self.theme {
            next.theme = theme;
        }
        if let Some(close_to_tray) = self.close_to_tray {
            next.close_to_tray = close_to_tray;
        }
        Ok(next)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedSettings {
    version: u32,
    #[serde(flatten)]
    settings: PersistedFields,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedFields {
    shortcut: String,
    shortcut_paused: bool,
    lang: String,
    default_mode: PostProcessMode,
    auto_copy: bool,
    hide_on_capture: bool,
    preserve_history: bool,
    history_limit: usize,
    theme: ThemeMode,
    close_to_tray: bool,
}

impl From<&AppSettings> for PersistedSettings {
    fn from(s: &AppSettings) -> Self {
        Self {
            version: SETTINGS_VERSION,
            settings: PersistedFields {
                shortcut: s.shortcut.clone(),
                shortcut_paused: s.shortcut_paused,
                lang: s.lang.clone(),
                default_mode: s.default_mode,
                auto_copy: s.auto_copy,
                hide_on_capture: s.hide_on_capture,
                preserve_history: s.preserve_history,
                history_limit: s.history_limit,
                theme: s.theme,
                close_to_tray: s.close_to_tray,
            },
        }
    }
}

impl From<PersistedSettings> for AppSettings {
    fn from(p: PersistedSettings) -> Self {
        Self {
            shortcut: p.settings.shortcut,
            shortcut_paused: p.settings.shortcut_paused,
            lang: p.settings.lang,
            default_mode: p.settings.default_mode,
            auto_copy: p.settings.auto_copy,
            hide_on_capture: p.settings.hide_on_capture,
            preserve_history: p.settings.preserve_history,
            history_limit: p.settings.history_limit,
            theme: p.settings.theme,
            close_to_tray: p.settings.close_to_tray,
            shortcut_status: None,
        }
        .sanitized()
    }
}

pub fn default_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("snapread").join("settings.json"))
}

pub fn load_settings(path: Option<&Path>) -> AppSettings {
    let mut settings = AppSettings::default();
    let (env_lang, env_warning) = resolve_lang_from_env();
    if let Some(warning) = env_warning {
        warn!("{warning}");
    }

    if let Some(cfg_path) = path {
        if cfg_path.exists() {
            match fs::read_to_string(cfg_path) {
                Ok(raw) => match serde_json::from_str::<PersistedSettings>(&raw) {
                    Ok(parsed) => {
                        if parsed.version > SETTINGS_VERSION {
                            warn!(
                                "Settings file version {} is newer than supported {}.",
                                parsed.version, SETTINGS_VERSION
                            );
                        }
                        return AppSettings::from(parsed);
                    }
                    Err(err) => {
                        warn!(
                            "Failed to parse settings file {}: {err}. Using defaults.",
                            cfg_path.display()
                        );
                    }
                },
                Err(err) => {
                    warn!(
                        "Failed to read settings file {}: {err}. Using defaults.",
                        cfg_path.display()
                    );
                }
            }
        }
    }

    settings.lang = env_lang;
    settings
}

pub fn save_settings(path: &Path, settings: &AppSettings) -> SnapResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| SnapReadError::internal("Settings path has no parent directory."))?;
    fs::create_dir_all(parent)
        .map_err(|err| SnapReadError::io("Unable to create settings directory.", err))?;

    let payload = PersistedSettings::from(settings);
    let json = serde_json::to_vec_pretty(&payload)
        .map_err(|err| SnapReadError::internal(format!("Failed to serialize settings: {err}")))?;

    // Atomic write-then-rename inside the same directory.
    let mut tmp = tempfile::Builder::new()
        .prefix(".settings-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(|err| SnapReadError::io("Unable to create temporary settings file.", err))?;

    tmp.write_all(&json)
        .map_err(|err| SnapReadError::io("Unable to write settings file.", err))?;
    tmp.flush()
        .map_err(|err| SnapReadError::io("Unable to flush settings file.", err))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o600));
    }

    tmp.persist(path).map_err(|err| {
        SnapReadError::io("Unable to replace settings file atomically.", err.error)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_settings_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");

        let settings = AppSettings {
            lang: "eng+deu".to_string(),
            default_mode: PostProcessMode::MarkdownCode,
            history_limit: 999, // clamped on sanitize
            ..Default::default()
        };
        let sanitized = settings.sanitized();
        assert_eq!(sanitized.history_limit, MAX_HISTORY_LIMIT);

        save_settings(&path, &sanitized).expect("save settings");
        let loaded = load_settings(Some(&path));
        assert_eq!(loaded.lang, "eng+deu");
        assert_eq!(loaded.default_mode, PostProcessMode::MarkdownCode);
        assert_eq!(loaded.history_limit, MAX_HISTORY_LIMIT);
        assert!(loaded.shortcut_status.is_none());

        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("\"version\": 1"));
        assert!(!raw.contains("shortcut_status"));
    }

    #[test]
    fn partial_update_validates_lang_and_shortcut() {
        let base = AppSettings::default();
        let bad_lang = PartialAppSettings {
            lang: Some("../bad".to_string()),
            ..Default::default()
        };
        assert!(bad_lang.apply_to(&base).is_err());

        let bad_shortcut = PartialAppSettings {
            shortcut: Some("   ".to_string()),
            ..Default::default()
        };
        assert!(bad_shortcut.apply_to(&base).is_err());

        let good = PartialAppSettings {
            auto_copy: Some(false),
            theme: Some(ThemeMode::Dark),
            ..Default::default()
        };
        let updated = good.apply_to(&base).unwrap();
        assert!(!updated.auto_copy);
        assert_eq!(updated.theme, ThemeMode::Dark);
    }
}
