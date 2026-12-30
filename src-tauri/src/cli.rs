use crate::clipboard::ClipboardHolder;
use crate::error::ErrorKind;
use crate::ocr::lang::validate_lang;
use crate::ocr::types::PostProcessMode;
use crate::pipeline;
use crate::settings::{default_config_path, load_settings};
use crate::shortcut::ShortcutStatus;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Gui {
        start_hidden: bool,
    },
    Capture {
        lang: Option<String>,
        mode: Option<PostProcessMode>,
        stdout: bool,
        copy: bool,
    },
    File {
        path: PathBuf,
        lang: Option<String>,
        mode: Option<PostProcessMode>,
        stdout: bool,
        copy: bool,
    },
    Doctor,
    Help,
    Version,
}

pub fn parse_args<I, S>(args: I) -> Result<CliAction, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let items: Vec<String> = args.into_iter().map(Into::into).collect();
    if items.is_empty() {
        return Ok(CliAction::Gui {
            start_hidden: false,
        });
    }

    let mut start_hidden = false;
    let mut do_capture = false;
    let mut file_path: Option<PathBuf> = None;
    let mut doctor = false;
    let mut lang: Option<String> = None;
    let mut mode: Option<PostProcessMode> = None;
    let mut stdout = false;
    let mut copy = false;

    let mut idx = 0usize;
    while idx < items.len() {
        let arg = items[idx].as_str();
        match arg {
            "-h" | "--help" => return Ok(CliAction::Help),
            "-V" | "--version" => return Ok(CliAction::Version),
            "--hidden" => start_hidden = true,
            "--capture" => do_capture = true,
            "--doctor" => doctor = true,
            "--stdout" => stdout = true,
            "--copy" => copy = true,
            "--file" => {
                idx += 1;
                let value = items
                    .get(idx)
                    .ok_or_else(|| "Missing path after --file".to_string())?;
                file_path = Some(PathBuf::from(value));
            }
            "--lang" => {
                idx += 1;
                let value = items
                    .get(idx)
                    .ok_or_else(|| "Missing language code after --lang".to_string())?;
                lang = Some(value.clone());
            }
            "--mode" => {
                idx += 1;
                let value = items
                    .get(idx)
                    .ok_or_else(|| "Missing mode after --mode".to_string())?;
                let parsed = PostProcessMode::parse_cli(value).ok_or_else(|| {
                    format!(
                        "Invalid --mode \"{value}\". Valid: auto, raw, single_line, unwrap, preserve_layout, markdown_table, markdown_code"
                    )
                })?;
                mode = Some(parsed);
            }
            other if other.starts_with('-') => {
                return Err(format!("Unknown flag: {other}. Run with --help for usage."));
            }
            _ => {
                // Ignore OS-supplied positional args (e.g. Finder/launcher metadata) when launching GUI.
            }
        }
        idx += 1;
    }

    if doctor {
        return Ok(CliAction::Doctor);
    }
    if let Some(path) = file_path {
        if !stdout && !copy {
            stdout = true;
        }
        return Ok(CliAction::File {
            path,
            lang,
            mode,
            stdout,
            copy,
        });
    }
    if do_capture {
        if !stdout && !copy {
            copy = true;
        }
        return Ok(CliAction::Capture {
            lang,
            mode,
            stdout,
            copy,
        });
    }

    Ok(CliAction::Gui { start_hidden })
}

/// Runs headless CLI actions and returns `Some(exit_code)`, or `None` to start the GUI.
pub fn maybe_run_cli() -> Option<i32> {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    if raw_args.is_empty() {
        return None;
    }

    let action = match parse_args(raw_args) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("snapread: {msg}");
            return Some(2);
        }
    };

    match action {
        CliAction::Gui { .. } => None,
        CliAction::Help => {
            println!(
                "SnapRead {} — local structured snip-to-text OCR\n\n\
                 USAGE:\n  \
                   snapread [--hidden]\n  \
                   snapread --capture [--mode MODE] [--lang LANG] [--stdout] [--copy]\n  \
                   snapread --file PATH [--mode MODE] [--lang LANG] [--stdout] [--copy]\n  \
                   snapread --doctor\n  \
                   snapread --version\n\n\
                 MODES:\n  \
                   auto, raw, single_line, unwrap, preserve_layout, markdown_table, markdown_code",
                env!("CARGO_PKG_VERSION")
            );
            Some(0)
        }
        CliAction::Version => {
            println!("snapread {}", env!("CARGO_PKG_VERSION"));
            Some(0)
        }
        CliAction::Doctor => {
            let settings = load_settings(default_config_path().as_deref());
            let status = ShortcutStatus {
                shortcut: settings.shortcut.clone(),
                registered: false,
                error: None,
                wayland_caveat: crate::shortcut::is_wayland_session(),
            };
            let report = pipeline::build_environment_report(&settings.lang, status);
            println!("SnapRead {} doctor", env!("CARGO_PKG_VERSION"));
            println!(
                "OS: {} ({} / {})",
                report.os, report.session_type, report.desktop_env
            );
            println!(
                "Tesseract: {} {}",
                if report.tesseract_found {
                    "found"
                } else {
                    "MISSING"
                },
                report.tesseract_version.as_deref().unwrap_or("")
            );
            if let Some(ref p) = report.tesseract_path {
                println!("  Path: {p}");
            }
            if !report.installed_langs.is_empty() {
                println!("  Languages: {}", report.installed_langs.join(", "));
            }
            println!(
                "Capture backend: {}",
                report.snipper_name.as_deref().unwrap_or("MISSING")
            );
            if let Some(granted) = report.screen_recording_granted {
                println!(
                    "Screen Recording permission: {}",
                    if granted { "granted" } else { "DENIED" }
                );
            }
            let has_errors = report
                .issues
                .iter()
                .any(|i| i.severity == pipeline::IssueSeverity::Error);
            for issue in &report.issues {
                let tag = match issue.severity {
                    pipeline::IssueSeverity::Error => "ERROR",
                    pipeline::IssueSeverity::Warning => "WARN",
                };
                println!("[{tag}] {}: {}", issue.title, issue.detail);
                if let Some(ref cmd) = issue.install_command {
                    println!("  Install: {cmd}");
                }
            }
            Some(if has_errors { 1 } else { 0 })
        }
        CliAction::Capture {
            lang,
            mode,
            stdout,
            copy,
        } => {
            let settings = load_settings(default_config_path().as_deref());
            let resolved_lang = match validate_lang(lang.as_deref().unwrap_or(&settings.lang)) {
                Ok(l) => l,
                Err(err) => {
                    eprintln!("snapread: {}", err.message);
                    return Some(1);
                }
            };
            let resolved_mode = mode.unwrap_or(settings.default_mode);
            match pipeline::run_headless_capture(&resolved_lang, resolved_mode) {
                Ok(result) => emit_headless_output(&result.text, stdout, copy),
                Err(err) if err.kind == ErrorKind::Cancelled => Some(130),
                Err(err) => {
                    eprintln!("snapread: {}", err.message);
                    if let Some(hint) = err.install_hint {
                        eprintln!("Hint: {hint}");
                    }
                    Some(1)
                }
            }
        }
        CliAction::File {
            path,
            lang,
            mode,
            stdout,
            copy,
        } => {
            let settings = load_settings(default_config_path().as_deref());
            let resolved_lang = match validate_lang(lang.as_deref().unwrap_or(&settings.lang)) {
                Ok(l) => l,
                Err(err) => {
                    eprintln!("snapread: {}", err.message);
                    return Some(1);
                }
            };
            let resolved_mode = mode.unwrap_or(settings.default_mode);
            match pipeline::run_headless_file(&path, &resolved_lang, resolved_mode) {
                Ok(result) => emit_headless_output(&result.text, stdout, copy),
                Err(err) => {
                    eprintln!("snapread: {}", err.message);
                    if let Some(hint) = err.install_hint {
                        eprintln!("Hint: {hint}");
                    }
                    Some(1)
                }
            }
        }
    }
}

pub fn should_start_hidden() -> bool {
    std::env::args().skip(1).any(|a| a == "--hidden")
}

fn emit_headless_output(text: &str, stdout: bool, copy: bool) -> Option<i32> {
    if copy {
        let holder = ClipboardHolder::new();
        if let Err(err) = holder.set_text(text) {
            eprintln!("snapread: {}", err.message);
            if stdout {
                println!("{text}");
            }
            return Some(1);
        }
    }
    if stdout {
        println!("{text}");
    }
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_modes_and_flags() {
        assert_eq!(
            parse_args(["--hidden"]).unwrap(),
            CliAction::Gui { start_hidden: true }
        );
        assert_eq!(
            parse_args([
                "--capture",
                "--mode",
                "markdown_table",
                "--lang",
                "eng+deu",
                "--stdout"
            ])
            .unwrap(),
            CliAction::Capture {
                lang: Some("eng+deu".to_string()),
                mode: Some(PostProcessMode::MarkdownTable),
                stdout: true,
                copy: false,
            }
        );
        assert_eq!(
            parse_args(["--file", "shot.png", "--copy"]).unwrap(),
            CliAction::File {
                path: PathBuf::from("shot.png"),
                lang: None,
                mode: None,
                stdout: false,
                copy: true,
            }
        );
        assert_eq!(parse_args(["--doctor"]).unwrap(), CliAction::Doctor);
        assert!(parse_args(["--mode", "invalid"]).is_err());
        assert!(parse_args(["--unknown"]).is_err());
    }
}
