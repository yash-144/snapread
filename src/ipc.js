/**
 * Safe wrapper around Tauri v2 global IPC & Event bridge.
 * Matches Section 4 (Shared IPC & Event Contract) verbatim.
 */

function getTauriCore() {
  const invoke =
    typeof window !== "undefined" ? window.__TAURI__?.core?.invoke : undefined;
  if (typeof invoke !== "function") {
    throw {
      kind: "internal",
      message: "SnapRead desktop bridge is unavailable.",
      detail:
        "window.__TAURI__.core.invoke is missing. Launch SnapRead via the Tauri desktop app rather than a standalone browser tab.",
      install_hint: null,
      text: null,
    };
  }
  return invoke;
}

function getTauriListen() {
  const listen =
    typeof window !== "undefined" ? window.__TAURI__?.event?.listen : undefined;
  return typeof listen === "function" ? listen : null;
}

export function isTauriAvailable() {
  return (
    typeof window !== "undefined" &&
    typeof window.__TAURI__?.core?.invoke === "function"
  );
}

export function invokeCommand(name, args) {
  const invoke = getTauriCore();
  return args === undefined ? invoke(name) : invoke(name, args);
}

/**
 * Subscribe to a backend event. Returns an unlisten function (no-op if bridge unavailable).
 */
export async function listenEvent(eventName, handler) {
  const listen = getTauriListen();
  if (!listen) {
    return () => {};
  }
  return listen(eventName, (event) => {
    handler(event?.payload);
  });
}

// --- Commands (Section 4 Contract) ---

export function captureAndOcr(options) {
  return invokeCommand(
    "capture_and_ocr",
    options ? { options } : {},
  );
}

export function captureScreenText() {
  return invokeCommand("capture_screen_text");
}

export function cancelCapture() {
  return invokeCommand("cancel_capture");
}

export function reformatLastOcr(mode) {
  return invokeCommand("reformat_last_ocr", { mode });
}

export function copyText(text) {
  return invokeCommand("copy_text", { text });
}

export function defaultShortcut() {
  return invokeCommand("default_shortcut");
}

export function getSettings() {
  return invokeCommand("get_settings");
}

export function updateSettings(settings) {
  return invokeCommand("update_settings", { settings });
}

export function setShortcutPaused(paused) {
  return invokeCommand("set_shortcut_paused", { paused });
}

export function checkEnvironment() {
  return invokeCommand("check_environment");
}

export function listOcrLanguages() {
  return invokeCommand("list_ocr_languages");
}

export function getHistory() {
  return invokeCommand("get_history");
}

export function deleteHistoryItem(id) {
  return invokeCommand("delete_history_item", { id });
}

export function clearHistory() {
  return invokeCommand("clear_history");
}

export function openPermissionSettings() {
  return invokeCommand("open_permission_settings");
}

// --- Event Names (Section 4 Contract) ---

export const EVENTS = {
  STATE: "snapread://state",
  RESULT: "snapread://result",
  ERROR: "snapread://error",
  SHORTCUT: "snapread://shortcut",
};
