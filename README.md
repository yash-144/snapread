# SnapRead

**Tiny, 100% local, cross-platform structured snip-to-clipboard OCR for developers and technical workers.**

Grab dark-mode code snippets, terminal logs, error strings, and tables (`Markdown` / `TSV` / layout-preserved text) in one hotkey across **Linux (Wayland & X11)**, **Windows**, and **macOS** — with zero accounts, zero cloud calls, and zero telemetry.

---

## Why SnapRead?

Basic plain-text OCR is now built into macOS and Windows. SnapRead targets the gap where built-ins and heavy OCR suites fall short:

- **Linux tiling-WM & cross-OS workflows:** Built for Hyprland, Sway, i3, GNOME, KDE, macOS, and Windows with one consistent hotkey and UI instead of a 350 MB Flatpak or X11-only tool.
- **Developer-focused recognition pipeline:** Native offline **Apple Vision** (`VNRecognizeTextRequestRevision3`) on macOS and built-in **`Windows.Media.Ocr`** on Windows (with `4096 px` downscale guard, CJK spacing fix, and BCP-47 mapping) — zero external OCR install on either OS — plus a hardened **Tesseract** pipeline (fallback on macOS/Windows, primary on Linux) with automatic dark-mode inversion, contrast normalization, alpha-composited transparency handling, Retina/HiDPI-aware scaling with decompression-bomb guards, quiet-zone padding, single-space normalization, and `preserve_interword_spaces`.
- **Structured post-processing:** Switch output modes instantaneously on the latest capture without re-snipping (`auto`, `raw`, `single_line`, `unwrap`, `preserve_layout`, `markdown_table`, `markdown_code`). Includes 6 s **Undo** for reformat, `Join lines`, `Trim`, and `Clear`.
- **Headless CLI:** Run `snapread --capture`, `--file <path>`, `--doctor`, or `--hidden` directly — great for Wayland compositor keybindings (Hyprland/Sway/i3), scripts, and local diagnostics.
- **Minimal desktop-native UI:** Flat zero-card layout with hairline dividers, unified dashed selection-rectangle + cursor mark, native macOS overlay titlebar, system tray & close-to-tray, locked UI chrome selection, full keyboard navigation, light/dark themes, and WCAG 2.2 AA contrast.
- **Local-only & privacy-first:** Ephemeral captures live in a per-capture `0700` temp directory and are deleted immediately after OCR. Session history stays strictly in memory.

---

## Features (v0.2)

- **Global hotkey in Rust** (`CommandOrControl+Shift+X` by default, configurable in **Settings**, pauseable from the tray or UI).
- **System tray & close-to-tray** so the shortcut stays active even when the window is hidden.
- **Non-destructive state handling:** Cancelling with `Esc` or hitting a clipboard error never wipes your previous or newly recognized text.
- **3-tab minimalist desktop UI (`Result` · `History` · `Settings`)** plus a **Diagnostics** view (accessible from **Settings**, with a tab alert dot when issues exist) that checks OCR engine, installed language packs, OS snipping backend, shortcut status, and macOS Screen Recording permission.
- **Headless CLI mode** (`--capture`, `--file`, `--doctor`, `--hidden`, `--help`, `--version`) for scripts and Wayland compositor bindings.
- **Keyboard-first workflow:** `⌘/Ctrl+1–3` tabs, `⌘/Ctrl+,` Settings, `⌘/Ctrl+Enter` capture, `⌘/Ctrl+Shift+C` copy (respects active text selections), roving arrow keys on tabs/modes/theme switcher, and `Esc` cancel/back without ever wiping prior output.
- **Configurable OCR language** via **Settings** (with human-readable language names) or `SNAPREAD_OCR_LANG` (e.g. `eng`, `eng+deu`). On macOS, Apple Vision auto-detects 18+ scripts offline with zero language packs required.
- **Hardened Tauri v2 shell:** Strict CSP (`default-src 'none'`), `freezePrototype: true`, minimal window capabilities (no `opener` plugin, no JS global-shortcut registration), locked UI chrome selection, and `cargo-deny` + `npm audit` + automated Rust & Node tests in CI.

### Post-Processing Modes

| Mode | Best For |
| --- | --- |
| `auto` | General technical captures with sensible formatting defaults |
| `raw` | Unmodified Tesseract output |
| `single_line` | Error IDs, hashes, tokens, or short strings |
| `unwrap` | Wrapped paragraphs, stack messages, and terminal prose |
| `preserve_layout` | Indented code blocks, YAML, and column-aligned logs |
| `markdown_table` | Tabular data formatted as a Markdown table |
| `markdown_code` | Code snippets wrapped in a fenced Markdown code block |

---

## Prerequisites & Platform Setup

- **macOS (12.0+):** Zero external OCR dependency — uses native on-device **Apple Vision** (`VNRecognizeTextRequestRevision3`) by default (Tesseract is optional fallback).
- **Windows (10/11):** Zero external OCR dependency — uses built-in **`Windows.Media.Ocr`** by default for installed Windows language packs (Tesseract is optional fallback).
- **Linux:** Requires **Tesseract OCR** (`tesseract`) and at least the English language pack (`eng`) installed on your system.

### Linux (Wayland & X11)

#### Debian / Ubuntu

The `.deb` release package declares `tesseract-ocr` and `tesseract-ocr-eng` as dependencies and recommends `slurp`, `grim`, `flameshot`, `gnome-screenshot`, and `kde-spectacle`.

For manual installation:

```bash
# Wayland (Hyprland / Sway / wlroots)
sudo apt-get install -y tesseract-ocr tesseract-ocr-eng slurp grim

# GNOME / KDE / X11 alternatives
sudo apt-get install -y tesseract-ocr tesseract-ocr-eng gnome-screenshot   # GNOME
sudo apt-get install -y tesseract-ocr tesseract-ocr-eng kde-spectacle      # KDE
sudo apt-get install -y tesseract-ocr tesseract-ocr-eng flameshot          # X11 / cross-DE
```

#### Fedora / RPM

The `.rpm` package declares `tesseract` and `tesseract-langpack-eng` as runtime dependencies. Install a snipping backend separately:

```bash
sudo dnf install -y tesseract tesseract-langpack-eng slurp grim   # Wayland (wlroots)
# or: sudo dnf install -y spectacle                                # KDE
# or: sudo dnf install -y gnome-screenshot                         # GNOME
# or: sudo dnf install -y flameshot                                # X11 / cross-DE
```

#### Arch Linux

```bash
sudo pacman -S tesseract tesseract-data-eng slurp grim
```

> **Wayland global shortcuts:** Wayland compositors restrict background apps from registering global hotkeys directly. If your compositor blocks SnapRead's shortcut, open the **Setup** diagnostics view for status and bind a compositor hotkey to trigger SnapRead, or trigger capture from the tray/window.

### macOS (12.0+)

No extra OCR or snipping installs are required: SnapRead uses **Apple Vision** (`objc2-vision`) for on-device OCR (with multi-script auto-detection) and the built-in `/usr/sbin/screencapture` tool for region selection.

1. *(Optional fallback engine)* Install Tesseract via Homebrew if you want Tesseract fallback or extra `.traineddata` packs:

   ```bash
   brew install tesseract
   brew install tesseract-lang   # optional extra language packs
   ```

2. **Grant Screen Recording permission:**
   - Open **System Settings → Privacy & Security → Screen Recording** and enable **SnapRead**.
   - Quit and reopen SnapRead once after granting permission.
   - *Local development note:* Sign `/Applications/SnapRead.app` with an **Apple Development** identity (`codesign --force --deep --options runtime --sign <IDENTITY> --entitlements src-tauri/Entitlements.plist /Applications/SnapRead.app`) instead of ad-hoc signing so macOS keeps Screen Recording permission across rebuilds instead of resetting on every `cdhash` change.

> **Unsigned release builds notice (v0.2):** Release `.dmg` builds are currently unsigned while Developer ID notarization is pending. Verify the download against `SHA256SUMS.txt` on the release page before opening. If Gatekeeper blocks first launch, review the warning carefully and use **System Settings → Privacy & Security → Open Anyway** only if you trust the verified release.

### Windows (10/11)

No extra OCR install is required for languages enabled in Windows: SnapRead uses built-in **`Windows.Media.Ocr`** by default (with automatic `4096 px` clamping and CJK spacing cleanup) and uses Windows' built-in `ms-screenclip:` snipping overlay.

1. *(Optional fallback engine)* Install Tesseract if you want extra language packs or a fallback engine:

   ```powershell
   winget install UB-Mannheim.TesseractOCR
   ```

> **Clipboard note:** `ms-screenclip:` briefly places the snipped region on the Windows clipboard so SnapRead can read and OCR it locally.

> **Unsigned builds notice (v0.2):** Release installers are currently unsigned while open-source Windows code signing onboarding is pending. Verify the download against `SHA256SUMS.txt` before installing.

---

## Use

1. Launch **SnapRead**.
2. Press `CommandOrControl+Shift+X` (or click **Capture** / use the tray icon).
3. Drag-select the region containing text, code, logs, or a table.
4. Paste anywhere (`Ctrl+V` / `Cmd+V`), or switch the formatting mode in the **Result** tab to reformat and copy again without re-snipping.

### CLI Usage

```bash
snapread --hidden                                       # start in tray / menu bar
snapread --capture [--mode MODE] [--lang LANG] [--stdout] [--copy]
snapread --file image.png --mode markdown_code --stdout # OCR an existing image
snapread --doctor                                       # inspect engine, tools & permissions
snapread --help
snapread --version
```

Modes: `auto`, `raw`, `single_line`, `unwrap`, `preserve_layout`, `markdown_table`, `markdown_code`.

### Setting the Default OCR Language

Change the language inside **Settings**, or pass `SNAPREAD_OCR_LANG` before starting the app (supports `+`-separated installed packs such as `eng+deu`):

```bash
SNAPREAD_OCR_LANG=eng+deu npm run tauri dev
```

Language codes are validated strictly (`[A-Za-z0-9_]+`, separated by `+`) before being passed to `tesseract`.

---

## Troubleshooting

- **Nothing happens or permission denied on macOS:** Check **System Settings → Privacy & Security → Screen Recording**, confirm **SnapRead** is enabled, and quit & reopen the app. If you previously ran an ad-hoc build, remove the old entry (`-`), reopen SnapRead, and re-enable it. Note that running `snapread --doctor` in a terminal checks your *terminal's* Screen Recording permission rather than `SnapRead.app`'s.
- **`tesseract` not found (Linux):** Open **Settings → Diagnostics** to verify the resolved binary path. On macOS (Apple Vision) and Windows (`Windows.Media.Ocr`), native OCR works without Tesseract; Homebrew paths (`/opt/homebrew/bin`, `/usr/local/bin`) and `C:\Program Files\Tesseract-OCR` are checked automatically for fallback.
- **Missing language pack:** Install the matching pack (`tesseract-ocr-<lang>` on Debian/Ubuntu, `tesseract-langpack-<lang>` on Fedora, `tesseract-data-<lang>` on Arch, or `brew install tesseract-lang` on macOS).
- **Cancel (`Esc`) or empty selection:** SnapRead exits cleanly without overwriting your previous result or clipboard text.
- **Wayland capture/clipboard issues:** Ensure `slurp` + `grim` (wlroots) or your DE's snipper (`spectacle`, `gnome-screenshot`, `flameshot`) is installed.

---

## Development & Verification

### Toolchain

- Node.js `20` (see `.nvmrc`)
- Rust `stable` with `rustfmt` and `clippy` (see `rust-toolchain.toml`)
- Platform Tauri v2 build prerequisites (on Ubuntu/Debian: `libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev libayatana-appindicator3-dev librsvg2-dev patchelf`)

### Common Commands

```bash
npm ci
npm run tauri dev

# Quality gates (mirrored in CI)
npm run check   # check:versions + check:js + node:test suite (59 tests)
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-targets   # 34 unit + integration tests
npx tauri build --no-bundle
```

---

## Releases & Supply Chain

Releases are built by GitHub Actions (`.github/workflows/release.yml`) on `v*` tags:

1. Verify every manifest matches the release version:

   ```bash
   node scripts/check-version-sync.mjs --tag v0.2.0
   ```

2. Push the tag:

   ```bash
   git tag v0.2.0
   git push origin v0.2.0
   ```

CI produces draft installers for Linux (`.deb`, `.rpm`), Windows, and macOS, verifies Linux package dependencies (`dpkg-deb -I`, `rpm -qpR`), generates `SHA256SUMS.txt`, and attaches GitHub build provenance attestations.

For macOS Developer ID signing and notarization setup in CI, see the [Tauri v2 macOS code signing documentation](https://v2.tauri.app/distribute/sign/macos/).

---

## Privacy, Security & License

- **Privacy Policy:** [PRIVACY.md](./PRIVACY.md) — zero cloud, zero telemetry, `0700` ephemeral temp captures, in-memory history.
- **Security Policy:** [SECURITY.md](./SECURITY.md) — private vulnerability reporting, threat model, hardening controls, and signing status.
- **License:** [MIT](./LICENSE) — Copyright (c) 2026 Yash.
