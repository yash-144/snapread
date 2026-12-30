# Security Policy

## Supported Versions

| Version | Supported |
| ------- | --------- |
| 0.2.x   | Yes       |
| < 0.2.0 | No        |

Users on versions prior to `0.2.0` should upgrade immediately. The `0.1.x` line used fixed `/tmp` capture paths without cleanup and shipped without a Content Security Policy.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately through GitHub Security Advisories:

- <https://github.com/yash-144/snapread/security/advisories/new>

When reporting, include:

1. Affected SnapRead version, operating system, and session type (e.g., Linux Wayland/Hyprland, Linux X11, macOS version, Windows version).
2. Minimal steps to reproduce or a proof of concept.
3. Expected vs. actual impact (e.g., local file disclosure, privilege escalation, command injection, DoS).

### Response Targets

- **Acknowledgment:** within 5 business days.
- **Triage & severity assessment:** within 10 business days.
- **Fix & advisory:** best effort based on severity, coordinated before public disclosure.

## Threat Model & Security Architecture

SnapRead is a **100% local desktop utility** with no cloud backend, no accounts, no built-in updater network requests, and no telemetry.

### Primary Trust Boundaries

1. **WebView ↔ Rust Core (Tauri v2 IPC):**
   - Strict `csp` and `devCsp` (`default-src 'none'`; scripts, styles, and fonts restricted to `'self'`; IPC restricted to `ipc:`/`ipc.localhost`; `base-uri`, `form-action`, `frame-ancestors`, and `object-src` set to `'none'`).
   - `freezePrototype: true` mitigates prototype-pollution tampering before frontend scripts run.
   - Minimal capability file (`src-tauri/capabilities/default.json`) with **no** `opener` plugin and **no** JavaScript global-shortcut registration permissions (`core:window:allow-start-dragging` is included only for the macOS overlay titlebar drag strip). Global shortcut binding lives exclusively in Rust.
   - Recognized text is rendered safely without interpreting HTML or scripts (`el()` blocks case-insensitive `on*` attributes). UI chrome locks text selection and disables default browser context menus outside editable/copyable text.
   - Static CSP, XSS-sink, accessibility, WCAG 2.2 AA contrast, and IPC-contract invariants are enforced automatically by `npm test`.
2. **Temporary Capture Storage:**
   - Ephemeral screenshots are created inside a per-capture private temporary directory (`0700` permissions on Unix) via `tempfile` rather than a fixed shared path in `/tmp`.
   - Temporary files are removed automatically when capture completes, fails, or is cancelled.
3. **External Capture & OCR Subprocesses:**
   - On macOS and Windows, default OCR runs **on-device** via **`Vision.framework`** (`objc2-vision`) and **`Windows.Media.Ocr`** (`windows` crate) without spawning a shell or external binary.
   - Subprocesses (`tesseract` and OS capture tools) are invoked with argument arrays (avoiding untrusted shell interpolation of language codes or file paths).
   - OCR language codes are validated against an allowlist pattern before being passed to `tesseract`.
   - Windows subprocesses suppress transient console windows where supported.
   - Image dimensions and pixel counts are bounded before decoding/preprocessing to mitigate decompression-bomb memory exhaustion.
   - OCR runs with `OMP_THREAD_LIMIT=1` and a subprocess timeout to prevent runaway CPU/memory usage.
4. **Local Clipboard & History:**
   - Clipboard access writes only the recognized text when requested or auto-copy is enabled. Note that OS clipboard managers, Windows Clipboard History, or Apple Universal Clipboard may retain or sync clipboard contents outside SnapRead's control.
   - OCR history is kept **in memory only** for the current session and is cleared on exit or via the UI.
5. **Supply Chain:**
   - Rust dependencies are checked with `cargo-deny` (`deny.toml`) for RustSec advisories, yanked crates, allowed licenses, wildcards, and unknown sources.
   - Node.js CLI dependencies are checked with `npm audit` in CI.
   - Version consistency across all manifests and release tags is enforced by `scripts/check-version-sync.mjs`.

### Release Integrity & Code Signing Status

- Release workflows generate `SHA256SUMS.txt` and GitHub build provenance attestations. Verify downloaded installers against the release checksums before installing.
- **Signing status (v0.2):** macOS and Windows release artifacts are currently **unsigned** while Developer ID notarization and open-source Windows code signing onboarding are pending. See the [macOS signing guide](https://v2.tauri.app/distribute/sign/macos/) for details on how signing will be wired in CI. For local macOS builds, signing with an **Apple Development** identity keeps TCC Screen Recording permission stable across rebuilds instead of resetting on ad-hoc `cdhash` changes.

### Out of Scope

- Attacks requiring an already-compromised user account, root/Administrator privileges, or physical access to an unlocked session.
- Vulnerabilities in third-party OS snipping tools (`grim`, `slurp`, `spectacle`, `flameshot`, `gnome-screenshot`, `screencapture`, `ms-screenclip:`) or upstream `tesseract` engines themselves (please report those upstream, though we welcome tracking issues for mitigations in SnapRead).
- Persistence of text inside third-party clipboard managers or OS screenshot/sync features.
