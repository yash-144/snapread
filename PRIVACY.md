# Privacy Policy

SnapRead is built to be **100% local**. It does not require an account, does not contact a cloud service, and collects **zero** analytics, crash reports, or telemetry.

## What SnapRead Processes

1. **Screen captures (ephemeral):**
   - When you trigger a capture, SnapRead saves the selected region only for the duration of OCR processing inside a user-private temporary directory (mode `0700` on Unix systems).
   - Capture files are deleted automatically immediately after OCR finishes, fails, or is cancelled.
   - SnapRead does not upload, index, or permanently archive screenshots.
2. **Recognized text & session history (in-memory only):**
   - Recognized text stays in memory for display, mode reformatting, and optional copy-to-clipboard.
   - Session history (if enabled) lives **only in memory** up to your configured limit, is never written to disk, and is wiped when you clear history or quit the app.
3. **Local settings:**
   - Preferences (hotkey, OCR language, default formatting mode, theme, tray/history options) are stored locally in your operating system's standard user configuration directory (mode `0600` on Unix). No secrets or captured content are stored there.
4. **On-device OCR engines:**
   - On macOS, SnapRead runs **Apple Vision** (`VNRecognizeTextRequestRevision3`) strictly on-device with no cloud API or Siri/Apple upload.
   - On Windows, SnapRead runs built-in **`Windows.Media.Ocr`** strictly offline on-device.
   - On Linux (and as fallback on macOS/Windows), SnapRead invokes your locally installed **Tesseract** binary.

## Network Activity

SnapRead makes **no outbound network requests** at runtime. There are no cloud OCR APIs, no analytics SDKs, no remote fonts, and no built-in auto-updater phoning home.

## OS & Third-Party Caveats

- **Clipboard persistence:** When SnapRead copies recognized text (or temporarily interacts with the clipboard on Windows during `ms-screenclip:` capture), your operating system or third-party clipboard managers (e.g., Windows Clipboard History, macOS Universal Clipboard / Handoff, or Linux clipboard daemons) may keep a local copy or sync clipboard contents according to your OS settings. Avoid capturing passwords, API keys, or secrets if clipboard syncing/history is active.
- **macOS Screen Recording permission:** macOS requires explicit Screen Recording permission (`NSScreenCaptureUsageDescription`) so `/usr/sbin/screencapture` can read the region you drag-select. SnapRead uses this access only when you initiate a capture and requests it via standard CoreGraphics APIs only when denied.
- **Linux snipping tools:** On Linux, SnapRead delegates region selection to installed desktop tools (e.g., `slurp` + `grim`, `kde-spectacle`, `gnome-screenshot`, or `flameshot`). Those tools operate under your desktop session's permissions.
- **Windows screen snipping:** On Windows, `ms-screenclip:` places the selected image onto the Windows clipboard briefly so SnapRead can read and OCR it locally.

## Contact

If you have questions about how SnapRead handles data, please open an issue at:

- <https://github.com/yash-144/snapread/issues>

For security-sensitive reports, see [SECURITY.md](./SECURITY.md).
