/**
 * Explicit UI state store & capture phase machine for SnapRead v0.2.
 *
 * Phases: "idle" | "selecting" | "recognizing" | "copied" | "cancelled" | "empty" | "error"
 */

export const VALID_PHASES = new Set([
  "idle",
  "selecting",
  "recognizing",
  "copied",
  "cancelled",
  "empty",
  "error",
]);

export function createInitialState() {
  return {
    phase: "idle",
    source: "button",
    statusMessage: "Ready",
    activeTab: "result", // "result" | "history" | "settings"
    showDiagnostics: false,
    lastResult: null,
    editedText: "",
    activeMode: "auto",
    undoBuffer: null, // { text, lastResult, activeMode }
    lastError: null, // SnapReadError | null
    shortcutError: null, // inline error for Settings recorder
    history: [],
    historySearch: "",
    historyConfirmClear: false,
    settings: {
      shortcut: "",
      shortcut_paused: false,
      lang: "eng",
      default_mode: "auto",
      auto_copy: true,
      hide_on_capture: true,
      preserve_history: true,
      history_limit: 25,
      theme: "system",
      close_to_tray: true,
    },
    defaultShortcutValue: "",
    shortcutStatus: {
      shortcut: "",
      registered: false,
      error: null,
      wayland_caveat: false,
    },
    environment: null,
    availableLanguages: [],
    monoMode: true,
    recordingShortcut: false,
    recheckingEnv: false,
    reformatting: false,
    copyFeedbackActive: false,
    clipboardRecoveryPromoted: false,
    isMac: false,
  };
}

export function isCaptureActive(phase) {
  return phase === "selecting" || phase === "recognizing";
}

export function setPhase(state, phase, source = null, message = null) {
  state.phase = VALID_PHASES.has(phase) ? phase : "idle";
  if (source) {
    state.source = source;
  }
  if (typeof message === "string") {
    state.statusMessage = message;
  }
}
