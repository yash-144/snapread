# SnapRead

SnapRead is a lightweight, local-first desktop tool that turns a quick screen snip into clipboard-ready text.

Press a shortcut, select a region, and the app extracts the text for you without sending anything to the cloud.

## Highlights

- One shortcut opens the snipping flow.
- Text is OCR'd locally and copied to the clipboard.
- Built with Tauri and Rust for a small footprint and fast startup.
- Designed to stay simple: no account, no sync, no background service requirement.

## Current Behavior

- Global shortcut: `CommandOrControl+Shift+X`
- OCR pipeline: capture -> preprocess -> OCR -> clipboard
- Platform capture support:
  - Linux: `slurp + grim`, with fallbacks to `gnome-screenshot`, `flameshot`, `scrot`, `maim`, and `import`
  - macOS: `screencapture -i`
  - Windows: `ms-screenclip:` with clipboard image extraction
- OCR preprocessing with grayscale conversion and upscaling for better recognition
- Minimal UI showing status, shortcut, and last OCR result

## Setup

### Requirements

- Rust toolchain
- Node.js and npm
- `tesseract` in `PATH`

### Linux notes

Install at least one snipping tool:

- Preferred: `slurp` and `grim`
- Alternative: `gnome-screenshot`
- Alternative: `flameshot`

If you are on Ubuntu or Debian:

```bash
sudo apt-get install -y tesseract-ocr gnome-screenshot
```

## Run locally

```bash
npm install
npm run tauri dev
```

## Build and Release for Multiple Platforms

This repository includes a native multi-platform release workflow at `.github/workflows/release.yml`.

- Linux builds run on `ubuntu-22.04`
  - Bundles: `.deb` and `.rpm`
- Windows builds run on `windows-latest`
- macOS builds run on `macos-latest`

How to trigger a release build:

1. Update versions if needed (`package.json` and `src-tauri/tauri.conf.json`).
2. Create and push a version tag:

```bash
git tag v0.1.0
git push origin v0.1.0
```

3. GitHub Actions will build installers and attach them to a draft release.

For signed production releases, configure these repository secrets:

- `APPLE_CERTIFICATE`
- `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_SIGNING_IDENTITY`
- `APPLE_ID`
- `APPLE_PASSWORD`
- `APPLE_TEAM_ID`
- `TAURI_SIGNING_PRIVATE_KEY`
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`

## Use

1. Launch the app.
2. Press `CommandOrControl+Shift+X`.
3. Select the area containing text.
4. Paste the recognized text anywhere you need it.

You can also click **Capture Text Now** in the app window.

## OCR Language Tuning

Set the OCR language before starting the app:

```bash
SNAPREAD_OCR_LANG=eng npm run tauri dev
```

For multiple installed language packs:

```bash
SNAPREAD_OCR_LANG=eng+deu npm run tauri dev
```

`READMYSCREEN_OCR_LANG` is still accepted for compatibility.

## Project Direction

The current implementation uses Tesseract as the cross-platform OCR baseline. The next step is to add native OCR adapters for Windows and macOS so the app can use the fastest and most accurate engine available on each platform.

Planned improvements:

- Native OCR on Windows with Windows OCR APIs
- Native OCR on macOS with Vision
- Tray/background mode for silent hotkey use
- Configurable shortcut and OCR language
- Better text layout reconstruction for pasted snippets

## Public Description

SnapRead is a fast, minimal screen-to-text utility for desktop users who want to grab text from anywhere on the screen and copy it immediately.
