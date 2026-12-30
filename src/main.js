/**
 * SnapRead v0.2 Frontend Controller (zero-bundler vanilla ES module).
 * Strict CSP safe: zero inline scripts, zero inline event handlers, zero innerHTML.
 */

import {
  EVENTS,
  cancelCapture,
  captureAndOcr,
  checkEnvironment,
  clearHistory,
  copyText,
  defaultShortcut,
  deleteHistoryItem,
  getHistory,
  getSettings,
  isTauriAvailable,
  listOcrLanguages,
  listenEvent,
  openPermissionSettings,
  reformatLastOcr,
  setShortcutPaused,
  updateSettings,
} from "./ipc.js";
import { createInitialState, isCaptureActive, setPhase } from "./state.js";
import {
  HISTORY_LIMIT_OPTIONS,
  ICONS,
  MODE_LABEL_MAP,
  MODE_SHORT_LABEL_MAP,
  POST_PROCESS_MODES,
  clearNode,
  countChars,
  countWords,
  detectIsMac,
  el,
  formatConfidence,
  formatDuration,
  formatLanguageName,
  formatRelativeTime,
  formatShortcutText,
  formatShortcutTokens,
  isSafeImageDataUrl,
  joinLines,
  keyboardEventToAccelerator,
  normalizeError,
  singleLinePreview,
  svgIcon,
  trimLines,
} from "./utils.js";

const STORAGE_THEME_KEY = "snapread:theme";
const STORAGE_MONO_KEY = "snapread:mono";

const ERROR_TITLES = {
  cancelled: "Capture cancelled",
  already_in_progress: "Capture in progress",
  timeout: "Capture timed out",
  permission_denied: "Screen Recording permission required",
  missing_capture_backend: "Capture tool missing",
  capture_failed: "Capture failed",
  invalid_image: "Invalid captured image",
  missing_ocr_engine: "Tesseract OCR not found",
  missing_language_pack: "OCR language pack missing",
  ocr_failed: "Text recognition failed",
  empty_ocr_result: "No text detected",
  clipboard_failed: "Clipboard copy failed",
  shortcut_conflict: "Shortcut already in use",
  shortcut_invalid: "Invalid shortcut",
  io: "File or I/O error",
  internal: "Unexpected error",
};

const state = createInitialState();
const dom = {};
const timers = {
  copyFlip: null,
  undoToast: null,
  badgeReset: null,
  relTime: null,
};
let lastHandledResultId = null;
let lastDiagnosticsTrigger = null;
let unlisteners = [];
let tauriReady = false;
let currentGlobalAlertAction = null;

/* ==========================================================================
   Theme & Announcer Helpers
   ========================================================================== */

function resolveTheme(pref) {
  if (pref === "light" || pref === "dark") return pref;
  try {
    return window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light";
  } catch {
    return "light";
  }
}

function applyTheme(pref) {
  const safePref =
    pref === "light" || pref === "dark" || pref === "system" ? pref : "system";
  const resolved = resolveTheme(safePref);
  document.documentElement.dataset.theme = resolved;
  document.documentElement.dataset.themePref = safePref;
  try {
    window.localStorage.setItem(STORAGE_THEME_KEY, safePref);
  } catch {
    // ignore storage failures
  }
}

function announce(message) {
  if (!dom.liveStatus || !message) return;
  dom.liveStatus.textContent = "";
  requestAnimationFrame(() => {
    dom.liveStatus.textContent = message;
  });
}

function renderKeycaps(container, accelerator) {
  clearNode(container);
  const tokens = formatShortcutTokens(accelerator, state.isMac);
  if (tokens.length === 0) {
    container.appendChild(el("kbd", { text: "Unset" }));
    return;
  }
  for (const token of tokens) {
    container.appendChild(el("kbd", { text: token }));
  }
}

async function copyStringWithFeedback(text, buttonEl, labelWhenCopied = "Copied") {
  const targetText = String(text ?? "");
  try {
    if (tauriReady) {
      await copyText(targetText);
    } else if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(targetText);
    } else {
      throw { kind: "clipboard_failed", message: "Clipboard unavailable." };
    }

    if (buttonEl) {
      const original = buttonEl.textContent;
      buttonEl.textContent = labelWhenCopied;
      buttonEl.setAttribute("aria-disabled", "true");
      window.setTimeout(() => {
        buttonEl.textContent = original;
        buttonEl.removeAttribute("aria-disabled");
      }, 1500);
    }
    return true;
  } catch (rawErr) {
    const err = normalizeError(rawErr);
    announce(err.message);
    return false;
  }
}

/* ==========================================================================
   DOM Lookup & Static Controls Init
   ========================================================================== */

function cacheDom() {
  const ids = [
    "phase-badge",
    "phase-badge-label",
    "settings-alert-dot",
    "global-alert",
    "global-alert-title",
    "global-alert-text",
    "global-alert-action",
    "main-tab-bar",
    "tab-result",
    "tab-history",
    "tab-settings",
    "history-count-badge",
    "panel-result",
    "panel-history",
    "panel-settings",
    "panel-diagnostics",
    "capture-btn",
    "capture-btn-icon",
    "capture-btn-spinner",
    "capture-btn-label",
    "capture-btn-shortcut",
    "cancel-capture-btn",
    "mode-switcher",
    "result-error-banner",
    "result-error-title",
    "result-error-message",
    "result-error-actions",
    "result-error-hint-wrap",
    "result-error-hint",
    "copy-error-hint-btn",
    "result-error-details-wrap",
    "result-error-detail",
    "copy-error-details-btn",
    "empty-state",
    "empty-shortcut-keys",
    "editor-wrap",
    "result-meta-bar",
    "thumb-preview-btn",
    "thumb-preview-img",
    "meta-chips",
    "result-output",
    "result-warnings",
    "undo-toast",
    "undo-toast-text",
    "undo-clear-btn",
    "copy-result-btn",
    "copy-result-icon",
    "copy-result-label",
    "join-lines-btn",
    "trim-lines-btn",
    "mono-toggle-btn",
    "clear-result-btn",
    "history-search",
    "history-clear-btn",
    "history-clear-confirm-btn",
    "history-clear-cancel-btn",
    "history-disabled-note",
    "history-open-settings-btn",
    "history-list",
    "history-empty",
    "shortcut-record-btn",
    "shortcut-record-value",
    "shortcut-reset-btn",
    "shortcut-error-msg",
    "shortcut-wayland-note",
    "setting-shortcut-paused",
    "setting-default-mode",
    "active-lang-code",
    "lang-chips",
    "setting-auto-copy",
    "setting-hide-on-capture",
    "setting-preserve-history",
    "setting-history-limit",
    "setting-close-to-tray",
    "close-to-tray-label",
    "close-to-tray-desc",
    "theme-segmented",
    "settings-env-summary",
    "settings-open-diagnostics-btn",
    "kbd-legend",
    "diagnostics-back-btn",
    "diagnostics-recheck-btn",
    "diagnostics-issues",
    "diagnostics-grid",
    "app-footer",
    "footer-left",
    "live-status",
    "thumb-dialog",
    "thumb-dialog-close",
    "thumb-dialog-img",
  ];
  for (const id of ids) {
    dom[toCamel(id)] = document.getElementById(id);
  }
}

function toCamel(kebab) {
  return kebab.replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
}

function buildStaticControls() {
  // Mode switcher (7 modes)
  clearNode(dom.modeSwitcher);
  for (const mode of POST_PROCESS_MODES) {
    const btn = el("button", {
      className: "mode-btn",
      type: "button",
      role: "radio",
      "aria-checked": String(mode.id === state.activeMode),
      "aria-label": mode.fullLabel,
      title: mode.fullLabel,
      dataset: { mode: mode.id },
      text: mode.label,
    });
    btn.addEventListener("click", () => handleModeSelect(mode.id));
    dom.modeSwitcher.appendChild(btn);
  }

  // Default mode select in Settings
  clearNode(dom.settingDefaultMode);
  for (const mode of POST_PROCESS_MODES) {
    dom.settingDefaultMode.appendChild(
      el("option", { value: mode.id, text: mode.fullLabel }),
    );
  }

  // History limit select
  clearNode(dom.settingHistoryLimit);
  for (const limit of HISTORY_LIMIT_OPTIONS) {
    dom.settingHistoryLimit.appendChild(
      el("option", { value: String(limit), text: `${limit} items` }),
    );
  }

  renderKeyboardLegend();
}

function renderKeyboardLegend() {
  clearNode(dom.kbdLegend);
  const globalTokens = formatShortcutTokens(
    state.settings.shortcut || state.defaultShortcutValue,
    state.isMac,
  );
  const mod = state.isMac ? ["⌘"] : ["Ctrl"];
  const entries = [
    ["Quick capture", globalTokens.length ? globalTokens : ["Unset"]],
    ["Capture", state.isMac ? ["⌘", "↩"] : ["Ctrl", "Enter"]],
    ["Copy result", state.isMac ? ["⌘", "⇧", "C"] : ["Ctrl", "Shift", "C"]],
    ["Tabs", [...mod, "1–3"]],
    ["Settings", [...mod, ","]],
    ["Cancel / Back", ["Esc"]],
  ];
  for (const [label, tokens] of entries) {
    const capWrap = el("span", { className: "kbd-group" });
    for (const token of tokens) {
      capWrap.appendChild(el("kbd", { text: token }));
    }
    dom.kbdLegend.appendChild(
      el("div", { className: "kbd-legend-item" }, [
        el("span", { text: label }),
        capWrap,
      ]),
    );
  }
}

/* ==========================================================================
   Rendering
   ========================================================================== */

function renderAll() {
  renderHeaderAndAlerts();
  renderNavigation();
  renderResultView();
  renderHistoryView();
  renderSettingsView();
  renderDiagnosticsView();
  renderFooter();
}

function renderHeaderAndAlerts() {
  const phase = state.phase;
  dom.phaseBadge.dataset.phase = phase;
  // Transient live states only — never duplicate "Paused" (alert banner handles it), "Ready", or "Issue".
  dom.phaseBadge.hidden =
    phase === "idle" || phase === "error" || phase === "empty";
  const badgeLabels = {
    idle: "",
    selecting: "Selecting",
    recognizing: "Reading",
    copied: "Copied",
    cancelled: "Cancelled",
    empty: "",
    error: "",
  };
  dom.phaseBadgeLabel.textContent = badgeLabels[phase] || "";

  const issues = state.environment?.issues || [];
  const hasErrors = issues.some((i) => i.severity === "error");
  const hasIssues = issues.length > 0;
  dom.settingsAlertDot.hidden = !hasIssues;

  // Only show the global top banner when not already showing the exact same error inline on Result.
  const hasInlineResultError =
    !state.showDiagnostics &&
    state.activeTab === "result" &&
    Boolean(state.lastError && state.lastError.kind !== "cancelled");

  let alertConfig = null;
  if (!tauriReady) {
    alertConfig = {
      severity: "error",
      title: "Bridge offline",
      text: "Open SnapRead as a desktop app to capture text.",
      actionLabel: null,
      onAction: null,
    };
  } else if (hasErrors && !state.showDiagnostics && !hasInlineResultError) {
    const first = issues.find((i) => i.severity === "error");
    alertConfig = {
      severity: "error",
      title: first.title,
      text: first.detail,
      actionLabel: "Fix",
      onAction: () => openDiagnostics(),
    };
  } else if (
    state.shortcutStatus &&
    !state.settings.shortcut_paused &&
    state.shortcutStatus.error &&
    !state.showDiagnostics &&
    !hasInlineResultError
  ) {
    alertConfig = {
      severity: "warning",
      title: "Shortcut unavailable",
      text: state.shortcutStatus.error,
      actionLabel: "Settings",
      onAction: () => switchTab("settings"),
    };
  } else if (state.settings.shortcut_paused && !state.showDiagnostics) {
    alertConfig = {
      severity: "warning",
      title: "Shortcut paused",
      text: `${formatShortcutText(state.settings.shortcut || state.defaultShortcutValue, state.isMac)}`,
      actionLabel: "Resume",
      onAction: () => handleShortcutPausedChange(false),
    };
  }

  if (alertConfig) {
    dom.globalAlert.hidden = false;
    dom.globalAlert.dataset.severity = alertConfig.severity;
    dom.globalAlertTitle.textContent = alertConfig.title;
    dom.globalAlertText.textContent = alertConfig.text;
    if (alertConfig.actionLabel && alertConfig.onAction) {
      dom.globalAlertAction.hidden = false;
      dom.globalAlertAction.textContent = alertConfig.actionLabel;
      currentGlobalAlertAction = alertConfig.onAction;
    } else {
      dom.globalAlertAction.hidden = true;
      currentGlobalAlertAction = null;
    }
  } else {
    dom.globalAlert.hidden = true;
    currentGlobalAlertAction = null;
  }

  // History badge
  const histCount = state.history.length;
  dom.historyCountBadge.hidden = histCount === 0;
  dom.historyCountBadge.textContent = String(histCount);
}

function renderNavigation() {
  const showDiag = state.showDiagnostics;
  dom.mainTabBar.hidden = showDiag;
  dom.panelDiagnostics.hidden = !showDiag;

  const tabs = [
    { key: "result", btn: dom.tabResult, panel: dom.panelResult },
    { key: "history", btn: dom.tabHistory, panel: dom.panelHistory },
    { key: "settings", btn: dom.tabSettings, panel: dom.panelSettings },
  ];

  for (const t of tabs) {
    const selected = !showDiag && state.activeTab === t.key;
    t.btn.setAttribute("aria-selected", String(selected));
    t.btn.tabIndex = selected ? 0 : -1;
    t.panel.hidden = !selected;
  }
}

function renderResultView() {
  const busy = isCaptureActive(state.phase);
  dom.captureBtn.disabled = busy || !tauriReady;
  dom.captureBtn.setAttribute("aria-busy", String(busy));
  dom.captureBtnIcon.hidden = busy;
  dom.captureBtnSpinner.hidden = !busy;
  dom.cancelCaptureBtn.hidden = !busy;

  if (state.phase === "selecting") {
    dom.captureBtnLabel.textContent = "Selecting region…";
  } else if (state.phase === "recognizing") {
    dom.captureBtnLabel.textContent = "Reading text…";
  } else {
    dom.captureBtnLabel.textContent = "Capture text";
  }

  const activeAccel = state.settings.shortcut || state.defaultShortcutValue;
  renderKeycaps(dom.captureBtnShortcut, activeAccel);
  renderKeycaps(dom.emptyShortcutKeys, activeAccel);

  // Mode switcher stays visible so users can pre-pick output format before snipping.
  // Disable backend reformatting when viewing a historical item so we never overwrite it with the latest capture.
  const viewingHistory = Boolean(state.lastResult?.fromHistory);
  for (const btn of dom.modeSwitcher.querySelectorAll(".mode-btn")) {
    const checked = btn.dataset.mode === state.activeMode;
    btn.setAttribute("aria-checked", String(checked));
    btn.tabIndex = checked ? 0 : -1;
    btn.disabled = busy || viewingHistory;
    btn.setAttribute(
      "aria-disabled",
      String(busy || state.reformatting || viewingHistory),
    );
    if (viewingHistory) {
      btn.title = "Reformat applies to the latest capture";
    } else {
      btn.title = MODE_LABEL_MAP[btn.dataset.mode] || "";
    }
  }

  renderResultErrorBanner();

  const hasVisibleError = Boolean(
    state.lastError && state.lastError.kind !== "cancelled",
  );
  dom.captureBtn.classList.remove("btn-primary", "btn-secondary");
  dom.captureBtn.classList.add("btn-capture");

  const hasText = state.editedText.length > 0;
  const showEditor = hasText || state.lastResult !== null || state.undoBuffer !== null;
  dom.modeSwitcher.hidden = false;
  dom.emptyState.hidden = showEditor || hasVisibleError;
  dom.editorWrap.hidden = !showEditor;

  if (showEditor) {
    if (dom.resultOutput.value !== state.editedText) {
      dom.resultOutput.value = state.editedText;
    }
    dom.resultOutput.classList.toggle("is-mono", state.monoMode);
    dom.monoToggleBtn.setAttribute("aria-pressed", String(state.monoMode));

    renderMetadataBar();
    renderWarnings();

    dom.undoToast.hidden = !state.undoBuffer;
    if (state.undoBuffer) {
      dom.undoToastText.textContent = state.undoBuffer.label || "Output updated.";
    }

    // Promote Copy button as primary recovery action on clipboard_failed
    const promoteCopy = state.clipboardRecoveryPromoted;
    dom.copyResultBtn.classList.toggle("btn-primary", promoteCopy);
    dom.copyResultBtn.classList.toggle("btn-secondary", !promoteCopy);
    dom.copyResultBtn.disabled = !hasText;
    dom.joinLinesBtn.disabled = !hasText;
    dom.trimLinesBtn.disabled = !hasText;
    dom.clearResultBtn.disabled = !hasText && state.lastResult === null;

    dom.copyResultLabel.textContent = state.copyFeedbackActive ? "Copied" : "Copy";
    clearNode(dom.copyResultIcon);
    dom.copyResultIcon.appendChild(
      svgIcon(state.copyFeedbackActive ? ICONS.check : ICONS.copy, 13),
    );
  }
}

function renderMetadataBar() {
  const res = state.lastResult;
  if (!res) {
    dom.resultMetaBar.hidden = true;
    return;
  }
  dom.resultMetaBar.hidden = false;

  if (isSafeImageDataUrl(res.thumbnail_data_url)) {
    dom.thumbPreviewBtn.hidden = false;
    dom.thumbPreviewImg.src = res.thumbnail_data_url;
  } else {
    dom.thumbPreviewBtn.hidden = true;
    dom.thumbPreviewImg.removeAttribute("src");
  }

  clearNode(dom.metaChips);
  const parts = [];
  parts.push(MODE_SHORT_LABEL_MAP[res.mode] || res.mode);
  if (res.fromHistory) parts.push("History");
  if (Array.isArray(res.dims) && res.dims.length === 2 && res.dims[0] > 0) {
    parts.push(`${res.dims[0]}×${res.dims[1]}`);
  }
  const conf = formatConfidence(res.mean_confidence);
  if (conf) parts.push(conf);
  if (res.was_inverted) parts.push("Inverted");
  const dur = formatDuration(res.duration_ms);
  if (dur) parts.push(dur);

  dom.metaChips.appendChild(
    el("span", {
      className: "meta-line",
      text: parts.filter(Boolean).join(" · "),
      title: MODE_LABEL_MAP[res.mode] || undefined,
    }),
  );
}

function renderWarnings() {
  const warnings = state.lastResult?.warnings;
  if (!Array.isArray(warnings) || warnings.length === 0) {
    dom.resultWarnings.hidden = true;
    return;
  }
  dom.resultWarnings.hidden = false;
  dom.resultWarnings.textContent = warnings.join(" · ");
}

function renderResultErrorBanner() {
  const err = state.lastError;
  if (!err || err.kind === "cancelled") {
    dom.resultErrorBanner.hidden = true;
    return;
  }

  dom.resultErrorBanner.hidden = false;
  dom.resultErrorTitle.textContent = ERROR_TITLES[err.kind] || "Error";
  dom.resultErrorMessage.textContent = err.message;

  clearNode(dom.resultErrorActions);
  if (err.kind === "clipboard_failed" && (state.editedText || err.text)) {
    const recoveryBtn = el("button", {
      className: "btn btn-compact btn-primary",
      type: "button",
      text: "Copy text",
    });
    recoveryBtn.addEventListener("click", () => handleCopyResult());
    dom.resultErrorActions.appendChild(recoveryBtn);
  }
  if (err.kind === "permission_denied") {
    const permBtn = el("button", {
      className: "btn btn-compact btn-primary",
      type: "button",
      text: "Open System Settings",
    });
    permBtn.addEventListener("click", () => handleOpenPermissionSettings());
    dom.resultErrorActions.appendChild(permBtn);
  }
  if (
    err.kind === "missing_ocr_engine" ||
    err.kind === "missing_capture_backend" ||
    err.kind === "missing_language_pack"
  ) {
    const setupBtn = el("button", {
      className: "btn btn-compact btn-secondary",
      type: "button",
      text: "Diagnostics",
    });
    setupBtn.addEventListener("click", () => openDiagnostics());
    dom.resultErrorActions.appendChild(setupBtn);
  }
  if (
    err.kind === "capture_failed" ||
    err.kind === "timeout" ||
    err.kind === "empty_ocr_result" ||
    err.kind === "ocr_failed"
  ) {
    const retryBtn = el("button", {
      className: "btn btn-compact btn-secondary",
      type: "button",
      text: "Retry",
    });
    retryBtn.addEventListener("click", () => handleCaptureClick());
    dom.resultErrorActions.appendChild(retryBtn);
  }

  if (err.install_hint) {
    dom.resultErrorHintWrap.hidden = false;
    dom.resultErrorHint.textContent = err.install_hint;
  } else {
    dom.resultErrorHintWrap.hidden = true;
  }

  const techBlob = [
    `kind: ${err.kind}`,
    err.detail ? `detail:\n${err.detail}` : null,
  ]
    .filter(Boolean)
    .join("\n");

  if (err.detail) {
    dom.resultErrorDetailsWrap.hidden = false;
    dom.resultErrorDetail.textContent = techBlob;
  } else {
    dom.resultErrorDetailsWrap.hidden = true;
  }
}

function renderHistoryView() {
  const disabled = !state.settings.preserve_history;
  dom.historyDisabledNote.hidden = !disabled;

  const query = state.historySearch.trim().toLowerCase();
  const filtered = state.history.filter((item) => {
    if (!query) return true;
    const hay = `${item.text || ""} ${item.mode || ""} ${item.languages || ""} ${item.engine || ""}`.toLowerCase();
    return hay.includes(query);
  });

  // Clear all controls
  const hasItems = state.history.length > 0;
  dom.historyClearBtn.hidden = !hasItems || state.historyConfirmClear;
  dom.historyClearConfirmBtn.hidden = !hasItems || !state.historyConfirmClear;
  dom.historyClearCancelBtn.hidden = !hasItems || !state.historyConfirmClear;

  clearNode(dom.historyList);

  if (filtered.length === 0) {
    dom.historyEmpty.hidden = false;
    const titleEl = dom.historyEmpty.querySelector(".empty-title");
    const copyEl = dom.historyEmpty.querySelector(".empty-copy");
    if (query && hasItems) {
      titleEl.textContent = "No matching captures";
      copyEl.textContent = "Try a shorter keyword or clear the search.";
    } else {
      titleEl.textContent = "No captures yet";
      copyEl.textContent = "Recent local captures appear here for this session.";
    }
    return;
  }

  dom.historyEmpty.hidden = true;
  for (const item of filtered) {
    const snippet = singleLinePreview(item.text, 60);
    const copyBtn = el("button", {
      className: "btn btn-compact btn-ghost",
      type: "button",
      "aria-label": `Copy capture: ${snippet}`,
      text: "Copy",
    });
    copyBtn.addEventListener("click", async () => {
      const ok = await copyStringWithFeedback(item.text, copyBtn, "Copied");
      if (ok) announce("Copied history item to clipboard.");
    });

    const openBtn = el("button", {
      className: "btn btn-compact btn-ghost",
      type: "button",
      "aria-label": `Open capture in editor: ${snippet}`,
      text: "Open",
    });
    openBtn.addEventListener("click", () => handleOpenHistoryItem(item));

    const delBtn = el("button", {
      className: "btn btn-compact btn-ghost btn-danger-quiet",
      type: "button",
      dataset: { deleteId: item.id },
      "aria-label": `Delete capture: ${snippet}`,
      title: "Delete",
    }, [svgIcon(ICONS.trash, 13)]);
    delBtn.addEventListener("click", () => handleDeleteHistoryItem(item.id));

    const metaPrefix = [
      MODE_SHORT_LABEL_MAP[item.mode] || item.mode,
      Number.isFinite(item.words) ? `${item.words}w` : null,
      formatDuration(item.duration_ms),
    ]
      .filter(Boolean)
      .join(" · ");
    const relTime = formatRelativeTime(item.timestamp_ms);
    const metaEl = el("span", {
      dataset: { ts: String(item.timestamp_ms || ""), metaPrefix },
      text: relTime ? `${metaPrefix} · ${relTime}` : metaPrefix,
    });

    const previewEl = el("p", {
      className: "history-item-preview",
      title: "Click to open in editor",
      text: (item.text || "").trimStart() || "(empty)",
    });
    previewEl.addEventListener("click", () => {
      if (!window.getSelection()?.toString()) {
        handleOpenHistoryItem(item);
      }
    });

    const card = el("article", { className: "history-item", role: "listitem" }, [
      previewEl,
      el("div", { className: "history-item-foot" }, [
        el("div", { className: "history-item-meta" }, [metaEl]),
        el("div", { className: "history-item-actions" }, [copyBtn, openBtn, delBtn]),
      ]),
    ]);
    dom.historyList.appendChild(card);
  }
}

function updateHistoryRelativeTimestamps() {
  for (const span of dom.historyList.querySelectorAll("[data-ts]")) {
    const ts = Number(span.dataset.ts);
    const prefix = span.dataset.metaPrefix || "";
    const rel = Number.isFinite(ts) && ts > 0 ? formatRelativeTime(ts) : "";
    span.textContent = rel ? `${prefix} · ${rel}` : prefix;
  }
}

function renderSettingsView() {
  // Shortcut recorder
  dom.shortcutRecordBtn.setAttribute("aria-pressed", String(state.recordingShortcut));
  if (state.recordingShortcut) {
    clearNode(dom.shortcutRecordValue);
    dom.shortcutRecordValue.appendChild(
      el("span", { text: "Press keys (Esc to cancel)" }),
    );
  } else {
    renderKeycaps(
      dom.shortcutRecordValue,
      state.settings.shortcut || state.defaultShortcutValue,
    );
  }
  dom.shortcutResetBtn.disabled =
    !state.defaultShortcutValue ||
    state.settings.shortcut === state.defaultShortcutValue;

  const shortcutErr = state.shortcutError || state.shortcutStatus?.error || null;
  if (shortcutErr) {
    dom.shortcutErrorMsg.hidden = false;
    dom.shortcutErrorMsg.textContent = shortcutErr;
  } else {
    dom.shortcutErrorMsg.hidden = true;
  }
  dom.shortcutWaylandNote.hidden = !state.shortcutStatus?.wayland_caveat;
  dom.settingShortcutPaused.checked = Boolean(state.settings.shortcut_paused);

  // Recognition
  dom.settingDefaultMode.value = state.settings.default_mode || "auto";
  const currentLang = state.settings.lang || "eng";
  dom.activeLangCode.textContent = currentLang;
  renderLanguageChips(currentLang);

  // Behavior
  dom.settingAutoCopy.checked = Boolean(state.settings.auto_copy);
  dom.settingHideOnCapture.checked = Boolean(state.settings.hide_on_capture);
  dom.settingPreserveHistory.checked = Boolean(state.settings.preserve_history);
  dom.settingHistoryLimit.value = String(state.settings.history_limit || 25);
  dom.settingHistoryLimit.disabled = !state.settings.preserve_history;
  dom.settingCloseToTray.checked = Boolean(state.settings.close_to_tray);
  dom.closeToTrayLabel.textContent = state.isMac
    ? "Keep in menu bar"
    : "Close to tray";
  dom.closeToTrayDesc.textContent = state.isMac
    ? "Stay active after closing window"
    : "Keep running in background";

  // Theme segmented control
  const themePref = state.settings.theme || "system";
  for (const btn of dom.themeSegmented.querySelectorAll(".seg-btn")) {
    const checked = btn.dataset.themeChoice === themePref;
    btn.setAttribute("aria-checked", String(checked));
    btn.tabIndex = checked ? 0 : -1;
  }

  // Env summary link
  const issues = state.environment?.issues || [];
  if (!state.environment) {
    dom.settingsEnvSummary.textContent = "Engine, capture & permissions.";
  } else if (issues.length === 0) {
    dom.settingsEnvSummary.textContent = "All checks passed.";
  } else {
    dom.settingsEnvSummary.textContent = `${issues.length} ${
      issues.length === 1 ? "issue" : "issues"
    } need attention.`;
  }
}

function renderLanguageChips(activeLangStr) {
  clearNode(dom.langChips);
  const selected = activeLangStr
    .split("+")
    .map((s) => s.trim())
    .filter(Boolean);
  const installedSet = new Set(state.availableLanguages);
  const allCodes = [
    ...state.availableLanguages,
    ...selected.filter((c) => !installedSet.has(c)),
  ];

  if (allCodes.length === 0) {
    dom.langChips.appendChild(
      el("span", {
        className: "setting-desc",
        text: "No installed OCR language packs detected yet.",
      }),
    );
    return;
  }

  for (const code of allCodes) {
    const isSelected = selected.includes(code);
    const isMissing = !installedSet.has(code);
    const humanName = formatLanguageName(code);
    const chipLabel = isMissing ? `${humanName} (missing)` : humanName;
    const chip = el("button", {
      className: isMissing ? "lang-chip lang-chip-missing" : "lang-chip",
      type: "button",
      "aria-pressed": String(isSelected),
      "aria-label": isMissing
        ? `${humanName} (${code}), not installed`
        : `${humanName} (${code})`,
      title: isMissing ? `${code} — not installed` : `${code} — ${humanName}`,
      text: chipLabel,
    });
    chip.addEventListener("click", () => handleLanguageToggle(code));
    dom.langChips.appendChild(chip);
  }
}

function renderDiagnosticsView() {
  dom.diagnosticsRecheckBtn.disabled = state.recheckingEnv || !tauriReady;
  dom.diagnosticsRecheckBtn.setAttribute(
    "aria-busy",
    String(state.recheckingEnv),
  );
  dom.diagnosticsRecheckBtn.textContent = state.recheckingEnv
    ? "Checking…"
    : "Re-check";

  clearNode(dom.diagnosticsIssues);
  clearNode(dom.diagnosticsGrid);

  const env = state.environment;
  if (!env) {
    dom.diagnosticsIssues.appendChild(
      el("div", { className: "issue-card", dataset: { severity: "warning" } }, [
        el("p", {
          className: "issue-card-detail",
          text: tauriReady
            ? "Environment diagnostics have not loaded yet. Click Re-check."
            : "Tauri desktop bridge is unavailable in this context.",
        }),
      ]),
    );
    return;
  }

  const issues = Array.isArray(env.issues) ? env.issues : [];
  if (issues.length === 0) {
    dom.diagnosticsIssues.appendChild(
      el("div", { className: "issue-card", dataset: { severity: "ok" } }, [
        el("div", { className: "issue-card-head" }, [
          el("span", { className: "severity-pill", text: "Ready" }),
          el("strong", {
            className: "issue-card-title",
            text: "All checks passed",
          }),
        ]),
        el("p", {
          className: "issue-card-detail",
          text: "Capture backend, Tesseract OCR, languages, and shortcut look healthy.",
        }),
      ]),
    );
  } else {
    for (const issue of issues) {
      const cardChildren = [
        el("div", { className: "issue-card-head" }, [
          el("span", {
            className: "severity-pill",
            text: issue.severity === "error" ? "Error" : "Warning",
          }),
          el("strong", { className: "issue-card-title", text: issue.title }),
        ]),
        el("p", { className: "issue-card-detail", text: issue.detail }),
      ];

      if (issue.install_command) {
        const copyCmdBtn = el("button", {
          className: "btn btn-compact btn-ghost",
          type: "button",
          text: "Copy command",
        });
        copyCmdBtn.addEventListener("click", () => {
          copyStringWithFeedback(issue.install_command, copyCmdBtn, "Copied");
        });
        cardChildren.push(
          el("div", { className: "hint-code-row" }, [
            el("code", { className: "code-snippet", text: issue.install_command }),
            copyCmdBtn,
          ]),
        );
      }

      if (issue.can_open_settings) {
        const openBtn = el("button", {
          className: "btn btn-compact btn-primary",
          type: "button",
          text: "Open System Settings",
        });
        openBtn.addEventListener("click", () => handleOpenPermissionSettings());
        cardChildren.push(
          el("div", { className: "issue-card-actions" }, [openBtn]),
        );
      }

      dom.diagnosticsIssues.appendChild(
        el("article", {
          className: "issue-card",
          dataset: { severity: issue.severity === "error" ? "error" : "warning" },
        }, cardChildren),
      );
    }
  }

  const addCell = (label, value, tone = "", wide = false) => {
    const valClass = tone ? `diag-value diag-value-${tone}` : "diag-value";
    dom.diagnosticsGrid.appendChild(
      el("div", { className: wide ? "diag-cell diag-cell-wide" : "diag-cell" }, [
        el("span", { className: "diag-label", text: label }),
        el("span", { className: valClass, text: value || "—" }),
      ]),
    );
  };

  addCell("OS", env.os);
  addCell("Session", env.session_type || "native");
  addCell("Desktop", env.desktop_env || "default");
  addCell(
    "Capture backend",
    env.snipper_found ? env.snipper_name || "Available" : "Missing",
    env.snipper_found ? "ok" : "bad",
  );
  addCell(
    "Tesseract OCR",
    env.tesseract_found ? env.tesseract_version || "Installed" : "Not found",
    env.tesseract_found ? "ok" : "bad",
  );
  if (typeof env.screen_recording_granted === "boolean") {
    addCell(
      "Screen Recording",
      env.screen_recording_granted ? "Granted" : "Permission required",
      env.screen_recording_granted ? "ok" : "bad",
    );
  }
  addCell(
    "Global shortcut",
    env.shortcut_status?.registered
      ? formatShortcutText(env.shortcut_status.shortcut, state.isMac)
      : env.shortcut_status?.wayland_caveat
        ? "Compositor managed"
        : state.settings.shortcut_paused
          ? "Paused"
          : "Not registered",
    env.shortcut_status?.registered ? "ok" : "warn",
  );

  if (env.tesseract_path) {
    addCell("Tesseract path", env.tesseract_path, "", true);
  }
  addCell(
    "Installed languages",
    Array.isArray(env.installed_langs) && env.installed_langs.length > 0
      ? env.installed_langs.join(", ")
      : "None found",
    Array.isArray(env.installed_langs) && env.installed_langs.length > 0 ? "" : "warn",
    true,
  );
}

function renderFooter() {
  let text = "";
  if (state.phase === "selecting" || state.phase === "recognizing") {
    text = state.statusMessage;
  } else if (state.phase === "copied" || state.phase === "cancelled") {
    text = state.statusMessage;
  } else if (state.activeTab === "result" && !state.showDiagnostics && state.editedText) {
    const words = countWords(state.editedText);
    const chars = countChars(state.editedText);
    text = `${words} ${words === 1 ? "word" : "words"} · ${chars} chars`;
  }

  dom.appFooter.hidden = text.length === 0;
  dom.footerLeft.textContent = text;
}

/* ==========================================================================
   Navigation & Actions
   ========================================================================== */

function switchTab(tabKey) {
  if (state.recordingShortcut) {
    cancelShortcutRecording();
  }
  state.showDiagnostics = false;
  state.activeTab = tabKey;
  state.historyConfirmClear = false;
  renderAll();
}

function openDiagnostics() {
  if (state.recordingShortcut) {
    cancelShortcutRecording();
  }
  lastDiagnosticsTrigger =
    document.activeElement instanceof HTMLElement ? document.activeElement : null;
  state.showDiagnostics = true;
  renderAll();
  dom.diagnosticsBackBtn.focus();
}

function closeDiagnostics() {
  state.showDiagnostics = false;
  renderAll();
  if (lastDiagnosticsTrigger && lastDiagnosticsTrigger.isConnected) {
    lastDiagnosticsTrigger.focus();
  }
  lastDiagnosticsTrigger = null;
}

function applyOcrResult(result, sourceEvent = false) {
  if (!result || typeof result !== "object") return;
  if (sourceEvent && result.id && result.id === lastHandledResultId) {
    return;
  }
  if (result.id) {
    lastHandledResultId = result.id;
  }

  const text = typeof result.text === "string" ? result.text : "";
  if (!text.trim()) {
    applySnapReadError({
      kind: "empty_ocr_result",
      message: "No text was detected in the selected region.",
      detail: null,
      install_hint: null,
      text: null,
    });
    return;
  }

  state.lastError = null;
  state.clipboardRecoveryPromoted = false;
  state.undoBuffer = null;
  clearTimeout(timers.undoToast);

  state.lastResult = { ...result, fromHistory: false };
  state.editedText = text;
  if (result.mode) {
    state.activeMode = result.mode;
  }

  if (result.clipboard_copied) {
    setPhase(state, "copied", null, "Copied to clipboard");
    announce(`Copied ${countWords(state.editedText)} words to clipboard.`);
    scheduleBadgeIdle(2800);
  } else {
    setPhase(state, "idle", null, "Text extracted");
    announce(`Extracted ${countWords(state.editedText)} words.`);
  }

  if (state.settings.preserve_history) {
    refreshHistory();
  }
  renderAll();
}

function applySnapReadError(rawErr) {
  const err = normalizeError(rawErr);

  // NEVER wipe previous extracted text on cancelled OR any error!
  if (err.kind === "cancelled") {
    state.lastError = null;
    setPhase(state, "cancelled", null, "Capture cancelled");
    announce("Capture cancelled. Previous output kept.");
    scheduleBadgeIdle(2200);
    renderAll();
    return;
  }

  // On clipboard_failed, preserve freshly recognized OCR text carried in err.text
  if (err.kind === "clipboard_failed") {
    if (typeof err.text === "string" && err.text.length > 0) {
      state.editedText = err.text;
    }
    state.clipboardRecoveryPromoted = true;
    state.lastError = err;
    setPhase(state, "error", null, "Copy failed — text kept in editor");
    announce("Clipboard copy failed. Recognized text is kept in the editor.");
    renderAll();
    return;
  }

  if (err.kind === "empty_ocr_result") {
    state.lastError = err;
    setPhase(state, "empty", null, "No text detected");
    renderAll();
    return;
  }

  state.lastError = err;
  setPhase(state, "error", null, ERROR_TITLES[err.kind] || "Error");
  // #result-error-banner carries role="alert"; skip redundant live-region speech.
  renderAll();
}

function scheduleBadgeIdle(delayMs) {
  clearTimeout(timers.badgeReset);
  timers.badgeReset = window.setTimeout(() => {
    if (
      state.phase === "copied" ||
      state.phase === "cancelled" ||
      state.phase === "empty"
    ) {
      setPhase(
        state,
        "idle",
        null,
        state.settings.shortcut_paused ? "Shortcut paused" : "Ready",
      );
      renderHeaderAndAlerts();
      renderFooter();
    }
  }, delayMs);
}

async function handleCaptureClick() {
  if (isCaptureActive(state.phase) || !tauriReady) return;
  if (state.showDiagnostics || state.activeTab !== "result") {
    state.showDiagnostics = false;
    state.activeTab = "result";
  }

  clearTimeout(timers.badgeReset);
  state.lastError = null;
  state.clipboardRecoveryPromoted = false;
  setPhase(state, "selecting", "button", "Select a region on screen…");
  announce("Select a region on screen.");
  renderAll();

  try {
    const result = await captureAndOcr({
      lang: state.settings.lang || "eng",
      mode: state.activeMode || "auto",
      copyToClipboard: Boolean(state.settings.auto_copy),
      hideWindow: Boolean(state.settings.hide_on_capture),
    });
    applyOcrResult(result, false);
  } catch (err) {
    applySnapReadError(err);
  }
}

async function handleCancelCapture() {
  if (!isCaptureActive(state.phase) || !tauriReady) return;
  state.statusMessage = "Cancelling capture…";
  renderFooter();
  try {
    await cancelCapture();
  } catch (rawErr) {
    const err = normalizeError(rawErr);
    announce(err.message);
  }
}

function saveUndoSnapshot(label) {
  clearTimeout(timers.undoToast);
  state.undoBuffer = {
    label,
    text: state.editedText,
    lastResult: state.lastResult,
    activeMode: state.activeMode,
  };
  timers.undoToast = window.setTimeout(() => {
    state.undoBuffer = null;
    renderResultView();
  }, 6000);
}

async function handleModeSelect(mode) {
  if (state.reformatting || isCaptureActive(state.phase)) return;
  if (mode === state.activeMode) return;
  if (state.lastResult?.fromHistory) {
    announce("Reformat only applies to the latest capture.");
    return;
  }

  const prevMode = state.activeMode;
  const prevText = state.editedText;
  state.activeMode = mode;
  renderResultView();

  if (!state.lastResult || !tauriReady) {
    announce(`Next capture mode: ${MODE_LABEL_MAP[mode] || mode}.`);
    return;
  }

  state.reformatting = true;
  renderResultView();
  try {
    const updated = await reformatLastOcr(mode);
    if (updated) {
      if (prevText !== (updated.text ?? "")) {
        saveUndoSnapshot(`Formatted as ${MODE_LABEL_MAP[mode] || mode}.`);
      }
      lastHandledResultId = updated.id || lastHandledResultId;
      state.lastResult = { ...updated, fromHistory: false };
      state.editedText = updated.text ?? "";
      state.activeMode = updated.mode || mode;
      state.statusMessage = `Formatted as ${MODE_LABEL_MAP[mode] || mode}`;
      announce(state.statusMessage);
    }
  } catch (rawErr) {
    state.activeMode = prevMode;
    applySnapReadError(rawErr);
  } finally {
    state.reformatting = false;
    renderAll();
  }
}

async function handleCopyResult() {
  if (!state.editedText) return;
  try {
    if (tauriReady) {
      await copyText(state.editedText);
    } else if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(state.editedText);
    } else {
      throw { kind: "clipboard_failed", message: "Clipboard unavailable." };
    }

    state.copyFeedbackActive = true;
    state.clipboardRecoveryPromoted = false;
    if (state.lastError?.kind === "clipboard_failed") {
      state.lastError = null;
    }
    setPhase(state, "copied", null, "Copied to clipboard");
    announce("Copied text to clipboard.");
    renderAll();

    clearTimeout(timers.copyFlip);
    timers.copyFlip = window.setTimeout(() => {
      state.copyFeedbackActive = false;
      renderResultView();
    }, 1800);
    scheduleBadgeIdle(2400);
  } catch (rawErr) {
    const err = normalizeError(rawErr);
    state.lastError = {
      ...err,
      kind: "clipboard_failed",
      text: state.editedText,
    };
    state.clipboardRecoveryPromoted = true;
    setPhase(state, "error", null, "Clipboard copy failed");
    announce(`Copy failed: ${err.message}`);
    renderAll();
  }
}

function handleJoinLines() {
  if (!state.editedText) return;
  const next = joinLines(state.editedText);
  if (next === state.editedText) return;
  saveUndoSnapshot("Joined wrapped lines.");
  state.editedText = next;
  state.statusMessage = "Joined wrapped lines";
  announce("Joined wrapped lines. Undo available.");
  renderResultView();
  renderFooter();
}

function handleTrimLines() {
  if (!state.editedText) return;
  const next = trimLines(state.editedText);
  if (next === state.editedText) return;
  saveUndoSnapshot("Trimmed whitespace.");
  state.editedText = next;
  state.statusMessage = "Trimmed whitespace";
  announce("Trimmed trailing whitespace. Undo available.");
  renderResultView();
  renderFooter();
}

function handleToggleMono() {
  state.monoMode = !state.monoMode;
  try {
    window.localStorage.setItem(STORAGE_MONO_KEY, state.monoMode ? "1" : "0");
  } catch {
    // ignore
  }
  renderResultView();
}

function handleClearResult() {
  if (!state.editedText && !state.lastResult) return;
  saveUndoSnapshot("Cleared output.");
  state.editedText = "";
  state.lastResult = null;
  state.clipboardRecoveryPromoted = false;
  if (state.lastError?.kind === "clipboard_failed") {
    state.lastError = null;
  }
  state.statusMessage = "Cleared output";
  announce("Cleared output. Undo available.");
  renderAll();
}

function handleUndoClear() {
  if (!state.undoBuffer) return;
  clearTimeout(timers.undoToast);
  state.editedText = state.undoBuffer.text;
  state.lastResult = state.undoBuffer.lastResult;
  state.activeMode = state.undoBuffer.activeMode;
  state.undoBuffer = null;
  state.statusMessage = "Restored output";
  announce("Restored previous output.");
  renderAll();
}

function handleOpenHistoryItem(item) {
  state.undoBuffer = null;
  clearTimeout(timers.undoToast);
  state.lastError = null;
  state.clipboardRecoveryPromoted = false;
  state.editedText = item.text || "";
  state.activeMode = item.mode || state.activeMode;
  state.lastResult = {
    id: item.id,
    fromHistory: true,
    text: item.text || "",
    raw_text: item.text || "",
    mode: item.mode || "auto",
    engine: item.engine || "",
    languages: item.languages || "",
    dims: [0, 0],
    words: item.words,
    mean_confidence: null,
    was_inverted: false,
    psm_used: 0,
    duration_ms: item.duration_ms,
    clipboard_copied: false,
    warnings: [],
    timestamp_ms: item.timestamp_ms,
    thumbnail_data_url: null,
  };
  state.showDiagnostics = false;
  state.activeTab = "result";
  state.statusMessage = "Loaded from history";
  announce("Loaded capture from history.");
  renderAll();
  dom.resultOutput.focus();
}

async function handleDeleteHistoryItem(id) {
  const buttonsBefore = [...dom.historyList.querySelectorAll("[data-delete-id]")];
  const idx = buttonsBefore.findIndex((b) => b.dataset.deleteId === id);
  try {
    await deleteHistoryItem(id);
    state.history = state.history.filter((item) => item.id !== id);
    announce("Deleted history item.");
    renderHistoryView();
    renderHeaderAndAlerts();
    const buttonsAfter = [...dom.historyList.querySelectorAll("[data-delete-id]")];
    if (buttonsAfter.length > 0) {
      const target = buttonsAfter[Math.min(idx, buttonsAfter.length - 1)];
      target?.focus();
    } else {
      dom.historySearch.focus();
    }
  } catch (rawErr) {
    announce(normalizeError(rawErr).message);
  }
}

async function handleConfirmClearHistory() {
  try {
    await clearHistory();
    state.history = [];
    state.historyConfirmClear = false;
    announce("Cleared history.");
    renderHistoryView();
    renderHeaderAndAlerts();
  } catch (rawErr) {
    announce(normalizeError(rawErr).message);
  }
}

/* ==========================================================================
   Settings Actions
   ========================================================================== */

async function persistSettingsPatch(patch, optimistic = true) {
  const previous = { ...state.settings };
  if (optimistic) {
    state.settings = { ...state.settings, ...patch };
    renderAll();
  }
  try {
    const updated = await updateSettings(patch);
    if (updated && typeof updated === "object") {
      state.settings = { ...state.settings, ...updated };
      if (updated.shortcut_status) {
        state.shortcutStatus = updated.shortcut_status;
      }
      if (patch.theme) {
        applyTheme(state.settings.theme);
      }
      if (patch.default_mode && !state.lastResult) {
        state.activeMode = state.settings.default_mode;
      }
    }
    state.shortcutError = null;
    renderAll();
    return { ok: true };
  } catch (rawErr) {
    state.settings = previous;
    if (patch.theme) applyTheme(previous.theme);
    const err = normalizeError(rawErr);
    if (err.kind === "shortcut_conflict" || err.kind === "shortcut_invalid") {
      state.shortcutError = err.message;
    } else {
      state.statusMessage = err.message;
    }
    announce(err.message);
    renderAll();
    return { ok: false, error: err };
  }
}

function startShortcutRecording() {
  if (state.recordingShortcut) {
    cancelShortcutRecording();
    return;
  }
  state.recordingShortcut = true;
  state.shortcutError = null;
  announce("Press a new key combination, or Escape to cancel.");
  renderSettingsView();
}

function cancelShortcutRecording() {
  state.recordingShortcut = false;
  renderSettingsView();
}

async function commitShortcutAccelerator(accelerator) {
  state.recordingShortcut = false;
  renderSettingsView();
  const res = await persistSettingsPatch({ shortcut: accelerator }, false);
  if (res.ok) {
    await refreshEnvironment();
    announce(`Shortcut set to ${formatShortcutText(accelerator, state.isMac)}.`);
  }
}

async function handleShortcutPausedChange(paused) {
  const prev = state.settings.shortcut_paused;
  state.settings.shortcut_paused = paused;
  renderAll();
  try {
    const status = await setShortcutPaused(paused);
    if (status && typeof status === "object") {
      state.shortcutStatus = status;
    }
    state.statusMessage = paused ? "Shortcut paused" : "Ready";
    announce(paused ? "Global shortcut paused." : "Global shortcut active.");
    renderAll();
  } catch (rawErr) {
    state.settings.shortcut_paused = prev;
    const err = normalizeError(rawErr);
    state.shortcutError = err.message;
    announce(err.message);
    renderAll();
  }
}

async function handleLanguageToggle(code) {
  const current = (state.settings.lang || "eng")
    .split("+")
    .map((s) => s.trim())
    .filter(Boolean);
  let next;
  if (current.includes(code)) {
    if (current.length === 1) {
      announce("Keep at least one OCR language selected.");
      return;
    }
    next = current.filter((c) => c !== code);
  } else {
    next = [...current, code];
  }
  await persistSettingsPatch({ lang: next.join("+") });
}

async function handleOpenPermissionSettings() {
  try {
    await openPermissionSettings();
    announce("Opened System Settings for Screen Recording.");
  } catch (rawErr) {
    const err = normalizeError(rawErr);
    announce(err.message);
    state.lastError = err;
    renderAll();
  }
}

async function refreshEnvironment() {
  if (!tauriReady) return;
  state.recheckingEnv = true;
  renderDiagnosticsView();
  try {
    const [env, langs] = await Promise.allSettled([
      checkEnvironment(),
      listOcrLanguages(),
    ]);
    if (env.status === "fulfilled" && env.value) {
      state.environment = env.value;
      state.isMac = detectIsMac(env.value.os);
      if (env.value.shortcut_status) {
        state.shortcutStatus = env.value.shortcut_status;
      }
      if (Array.isArray(env.value.installed_langs)) {
        state.availableLanguages = env.value.installed_langs;
      }
    }
    if (langs.status === "fulfilled" && Array.isArray(langs.value)) {
      state.availableLanguages = langs.value;
    }
    renderKeyboardLegend();
    announce("Diagnostics updated.");
  } finally {
    state.recheckingEnv = false;
    renderAll();
  }
}

async function refreshHistory() {
  if (!tauriReady) return;
  try {
    const items = await getHistory();
    if (Array.isArray(items)) {
      state.history = items;
      renderHistoryView();
      renderHeaderAndAlerts();
    }
  } catch {
    // non-fatal
  }
}

/* ==========================================================================
   Event Wiring & Keyboard Shortcuts
   ========================================================================== */

function bindEvents() {
  // Global alert action button (bound once; no .onclick property assignment)
  dom.globalAlertAction.addEventListener("click", () => {
    if (typeof currentGlobalAlertAction === "function") {
      currentGlobalAlertAction();
    }
  });

  // Tabs & APG keyboard navigation
  const tabList = [
    { key: "result", btn: dom.tabResult },
    { key: "history", btn: dom.tabHistory },
    { key: "settings", btn: dom.tabSettings },
  ];
  tabList.forEach((tab, idx) => {
    tab.btn.addEventListener("click", () => switchTab(tab.key));
    tab.btn.addEventListener("keydown", (event) => {
      let nextIdx = null;
      if (event.key === "ArrowRight") nextIdx = (idx + 1) % tabList.length;
      else if (event.key === "ArrowLeft")
        nextIdx = (idx - 1 + tabList.length) % tabList.length;
      else if (event.key === "Home") nextIdx = 0;
      else if (event.key === "End") nextIdx = tabList.length - 1;
      if (nextIdx !== null) {
        event.preventDefault();
        switchTab(tabList[nextIdx].key);
        tabList[nextIdx].btn.focus();
      }
    });
  });

  // Mode switcher Arrow navigation
  dom.modeSwitcher.addEventListener("keydown", (event) => {
    const idx = POST_PROCESS_MODES.findIndex((m) => m.id === state.activeMode);
    let nextIdx = null;
    if (event.key === "ArrowRight")
      nextIdx = (idx + 1) % POST_PROCESS_MODES.length;
    else if (event.key === "ArrowLeft")
      nextIdx =
        (idx - 1 + POST_PROCESS_MODES.length) % POST_PROCESS_MODES.length;
    if (nextIdx !== null) {
      event.preventDefault();
      const targetMode = POST_PROCESS_MODES[nextIdx].id;
      handleModeSelect(targetMode);
      const targetBtn = dom.modeSwitcher.querySelector(
        `[data-mode="${targetMode}"]`,
      );
      targetBtn?.focus();
    }
  });

  // Result view actions
  dom.captureBtn.addEventListener("click", () => handleCaptureClick());
  dom.cancelCaptureBtn.addEventListener("click", () => handleCancelCapture());
  dom.resultOutput.addEventListener("input", () => {
    state.editedText = dom.resultOutput.value;
    if (state.undoBuffer) {
      state.undoBuffer = null;
      clearTimeout(timers.undoToast);
      dom.undoToast.hidden = true;
    }
    const hasText = state.editedText.length > 0;
    dom.copyResultBtn.disabled = !hasText;
    dom.joinLinesBtn.disabled = !hasText;
    dom.trimLinesBtn.disabled = !hasText;
    renderFooter();
  });
  dom.copyResultBtn.addEventListener("click", () => handleCopyResult());
  dom.joinLinesBtn.addEventListener("click", () => handleJoinLines());
  dom.trimLinesBtn.addEventListener("click", () => handleTrimLines());
  dom.monoToggleBtn.addEventListener("click", () => handleToggleMono());
  dom.clearResultBtn.addEventListener("click", () => handleClearResult());
  dom.undoClearBtn.addEventListener("click", () => handleUndoClear());

  dom.copyErrorHintBtn.addEventListener("click", () => {
    if (state.lastError?.install_hint) {
      copyStringWithFeedback(
        state.lastError.install_hint,
        dom.copyErrorHintBtn,
        "Copied",
      );
    }
  });
  dom.copyErrorDetailsBtn.addEventListener("click", () => {
    copyStringWithFeedback(
      dom.resultErrorDetail.textContent || "",
      dom.copyErrorDetailsBtn,
      "Copied",
    );
  });

  // Thumbnail dialog
  dom.thumbPreviewBtn.addEventListener("click", () => {
    const src = state.lastResult?.thumbnail_data_url;
    if (!isSafeImageDataUrl(src)) return;
    dom.thumbDialogImg.src = src;
    dom.thumbDialog.showModal();
  });
  dom.thumbDialogClose.addEventListener("click", () => dom.thumbDialog.close());
  dom.thumbDialog.addEventListener("click", (event) => {
    if (event.target === dom.thumbDialog) {
      dom.thumbDialog.close();
    }
  });

  // History view
  dom.historySearch.addEventListener("input", () => {
    state.historySearch = dom.historySearch.value;
    renderHistoryView();
    const count = dom.historyList.children.length;
    announce(
      state.historySearch.trim()
        ? `${count} matching ${count === 1 ? "capture" : "captures"}.`
        : `${count} ${count === 1 ? "capture" : "captures"}.`,
    );
  });
  dom.historyClearBtn.addEventListener("click", () => {
    state.historyConfirmClear = true;
    renderHistoryView();
    dom.historyClearConfirmBtn.focus();
  });
  dom.historyClearCancelBtn.addEventListener("click", () => {
    state.historyConfirmClear = false;
    renderHistoryView();
    dom.historyClearBtn.focus();
  });
  dom.historyClearConfirmBtn.addEventListener("click", () =>
    handleConfirmClearHistory(),
  );
  dom.historyOpenSettingsBtn.addEventListener("click", () =>
    switchTab("settings"),
  );

  // Settings view
  dom.shortcutRecordBtn.addEventListener("click", () =>
    startShortcutRecording(),
  );
  dom.shortcutRecordBtn.addEventListener("blur", () => {
    if (state.recordingShortcut) cancelShortcutRecording();
  });
  dom.shortcutResetBtn.addEventListener("click", () => {
    if (state.defaultShortcutValue) {
      commitShortcutAccelerator(state.defaultShortcutValue);
    }
  });
  dom.settingShortcutPaused.addEventListener("change", () =>
    handleShortcutPausedChange(dom.settingShortcutPaused.checked),
  );
  dom.settingDefaultMode.addEventListener("change", () => {
    const mode = dom.settingDefaultMode.value;
    persistSettingsPatch({ default_mode: mode });
  });
  dom.settingAutoCopy.addEventListener("change", () =>
    persistSettingsPatch({ auto_copy: dom.settingAutoCopy.checked }),
  );
  dom.settingHideOnCapture.addEventListener("change", () =>
    persistSettingsPatch({
      hide_on_capture: dom.settingHideOnCapture.checked,
    }),
  );
  dom.settingPreserveHistory.addEventListener("change", () =>
    persistSettingsPatch({
      preserve_history: dom.settingPreserveHistory.checked,
    }),
  );
  dom.settingHistoryLimit.addEventListener("change", () => {
    const num = Number.parseInt(dom.settingHistoryLimit.value, 10);
    if (Number.isFinite(num) && num > 0) {
      persistSettingsPatch({ history_limit: num });
    }
  });
  dom.settingCloseToTray.addEventListener("change", () =>
    persistSettingsPatch({ close_to_tray: dom.settingCloseToTray.checked }),
  );

  // Theme segmented control (with full roving-tabindex arrow-key navigation)
  const themeButtons = [...dom.themeSegmented.querySelectorAll(".seg-btn")];
  themeButtons.forEach((btn, idx) => {
    btn.addEventListener("click", () => {
      const choice = btn.dataset.themeChoice;
      applyTheme(choice);
      persistSettingsPatch({ theme: choice });
    });
    btn.addEventListener("keydown", (event) => {
      let nextIdx = null;
      if (event.key === "ArrowRight" || event.key === "ArrowDown") {
        nextIdx = (idx + 1) % themeButtons.length;
      } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
        nextIdx = (idx - 1 + themeButtons.length) % themeButtons.length;
      } else if (event.key === "Home") {
        nextIdx = 0;
      } else if (event.key === "End") {
        nextIdx = themeButtons.length - 1;
      }
      if (nextIdx !== null) {
        event.preventDefault();
        const nextBtn = themeButtons[nextIdx];
        const choice = nextBtn.dataset.themeChoice;
        applyTheme(choice);
        persistSettingsPatch({ theme: choice });
        nextBtn.focus();
      }
    });
  });

  dom.settingsOpenDiagnosticsBtn.addEventListener("click", () =>
    openDiagnostics(),
  );

  // Diagnostics view
  dom.diagnosticsBackBtn.addEventListener("click", () => closeDiagnostics());
  dom.diagnosticsRecheckBtn.addEventListener("click", () =>
    refreshEnvironment(),
  );

  // OS theme live sync when preference is "system"
  try {
    const mql = window.matchMedia("(prefers-color-scheme: dark)");
    mql.addEventListener("change", () => {
      if ((state.settings.theme || "system") === "system") {
        applyTheme("system");
      }
    });
  } catch {
    // ignore
  }

  // Global keyboard shortcuts + recorder capture
  window.addEventListener("keydown", handleGlobalKeydown, true);

  // Native desktop behavior: suppress browser context menu on UI chrome
  // (keep it for actual editable/copyable content) and block ghost drags.
  document.addEventListener("contextmenu", (event) => {
    const target = event.target;
    if (
      target instanceof Element &&
      target.closest(
        "input, textarea, pre, code, .history-item-preview, .diag-value, .inline-error-message, .issue-card-detail",
      )
    ) {
      return;
    }
    event.preventDefault();
  });
  document.addEventListener("dragstart", (event) => {
    const target = event.target;
    if (target instanceof Element && !target.closest("input, textarea")) {
      event.preventDefault();
    }
  });

  // Keep history relative timestamps fresh without tearing down DOM or dropping focus
  timers.relTime = window.setInterval(() => {
    if (state.activeTab === "history" && state.history.length > 0 && !state.showDiagnostics) {
      updateHistoryRelativeTimestamps();
    }
  }, 30000);
}

function handleGlobalKeydown(event) {
  // Exclusive handling while recording a new shortcut
  if (state.recordingShortcut) {
    // Allow unmodified Tab to exit shortcut recording and move focus normally.
    if (
      event.key === "Tab" &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.altKey
    ) {
      cancelShortcutRecording();
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      cancelShortcutRecording();
      announce("Shortcut recording cancelled.");
      return;
    }
    const parsed = keyboardEventToAccelerator(event, state.isMac);
    if (parsed === null) return; // modifier-only
    if (parsed.error) {
      state.shortcutError = parsed.error;
      renderSettingsView();
      return;
    }
    commitShortcutAccelerator(parsed.accelerator);
    return;
  }

  // Escape priority: close dialog -> cancel active capture -> cancel clear confirm -> close diagnostics
  if (event.key === "Escape") {
    if (dom.thumbDialog.open) {
      return; // native dialog handles close
    }
    if (isCaptureActive(state.phase)) {
      event.preventDefault();
      handleCancelCapture();
      return;
    }
    if (state.historyConfirmClear) {
      event.preventDefault();
      state.historyConfirmClear = false;
      renderHistoryView();
      dom.historyClearBtn.focus();
      return;
    }
    if (state.showDiagnostics) {
      event.preventDefault();
      closeDiagnostics();
    }
    return;
  }

  // Suppress browser-like reload / print shortcuts inside the desktop utility.
  if (event.key === "F5") {
    event.preventDefault();
    return;
  }

  const mod = state.isMac ? event.metaKey : event.ctrlKey;
  if (!mod || event.altKey) return;

  if (!event.shiftKey && (event.key === "r" || event.key === "R" || event.key === "p" || event.key === "P")) {
    event.preventDefault();
    return;
  }

  if (!event.shiftKey && event.key === "1") {
    event.preventDefault();
    switchTab("result");
  } else if (!event.shiftKey && event.key === "2") {
    event.preventDefault();
    switchTab("history");
  } else if (!event.shiftKey && (event.key === "3" || event.key === ",")) {
    event.preventDefault();
    switchTab("settings");
  } else if (!event.shiftKey && event.key === "Enter") {
    const activeEl = document.activeElement;
    if (
      activeEl === dom.historySearch ||
      activeEl === dom.resultOutput ||
      activeEl?.tagName === "TEXTAREA" ||
      activeEl?.tagName === "INPUT"
    ) {
      return;
    }
    event.preventDefault();
    handleCaptureClick();
  } else if (event.shiftKey && (event.key === "c" || event.key === "C")) {
    const activeEl = document.activeElement;
    const hasEditorSelection =
      activeEl === dom.resultOutput &&
      dom.resultOutput.selectionStart !== dom.resultOutput.selectionEnd;
    const hasWindowSelection = Boolean(window.getSelection()?.toString());
    if (!hasEditorSelection && !hasWindowSelection && state.editedText) {
      event.preventDefault();
      handleCopyResult();
    }
  }
}

async function subscribeBackendEvents() {
  if (!tauriReady) return;
  const phaseMessages = {
    idle: "Ready",
    selecting: "Select a region on screen…",
    recognizing: "Recognizing text locally…",
    copied: "Copied to clipboard",
    cancelled: "Capture cancelled",
    empty: "No text detected",
    error: "Attention needed",
  };

  unlisteners = await Promise.all([
    listenEvent(EVENTS.STATE, (payload) => {
      if (!payload || typeof payload !== "object") return;
      const phase = payload.phase;
      if (phase === "cancelled") {
        // Never wipe prior output on cancel event
        setPhase(state, "cancelled", payload.source || null, "Capture cancelled");
        scheduleBadgeIdle(2200);
      } else {
        setPhase(
          state,
          phase,
          payload.source || null,
          phaseMessages[phase] || state.statusMessage,
        );
      }
      renderHeaderAndAlerts();
      renderResultView();
      renderFooter();
    }),
    listenEvent(EVENTS.RESULT, (payload) => {
      applyOcrResult(payload, true);
    }),
    listenEvent(EVENTS.ERROR, (payload) => {
      applySnapReadError(payload);
    }),
    listenEvent(EVENTS.SHORTCUT, (payload) => {
      if (!payload || typeof payload !== "object") return;
      state.shortcutStatus = payload;
      if (payload.error && !state.settings.shortcut_paused) {
        state.shortcutError = payload.error;
      } else {
        state.shortcutError = null;
      }
      renderHeaderAndAlerts();
      renderSettingsView();
      renderDiagnosticsView();
    }),
  ]);
}

async function bootstrap() {
  cacheDom();
  state.isMac = detectIsMac();

  try {
    const savedMono = window.localStorage.getItem(STORAGE_MONO_KEY);
    if (savedMono === "0") state.monoMode = false;
  } catch {
    // ignore
  }

  buildStaticControls();
  bindEvents();

  tauriReady = isTauriAvailable();
  if (!tauriReady) {
    setPhase(state, "error", null, "Desktop bridge unavailable");
    renderAll();
    return;
  }

  await subscribeBackendEvents();

  const [settingsRes, defaultScRes, envRes, langsRes, histRes] =
    await Promise.allSettled([
      getSettings(),
      defaultShortcut(),
      checkEnvironment(),
      listOcrLanguages(),
      getHistory(),
    ]);

  if (settingsRes.status === "fulfilled" && settingsRes.value) {
    state.settings = { ...state.settings, ...settingsRes.value };
    state.activeMode = state.settings.default_mode || "auto";
    if (settingsRes.value.shortcut_status) {
      state.shortcutStatus = settingsRes.value.shortcut_status;
    }
    applyTheme(state.settings.theme || "system");
  }

  if (defaultScRes.status === "fulfilled" && typeof defaultScRes.value === "string") {
    state.defaultShortcutValue = defaultScRes.value;
    if (!state.settings.shortcut) {
      state.settings.shortcut = defaultScRes.value;
    }
  }

  if (envRes.status === "fulfilled" && envRes.value) {
    state.environment = envRes.value;
    state.isMac = detectIsMac(envRes.value.os);
    document.documentElement.dataset.platform = state.isMac ? "mac" : "other";
    if (envRes.value.shortcut_status) {
      state.shortcutStatus = envRes.value.shortcut_status;
    }
    if (Array.isArray(envRes.value.installed_langs)) {
      state.availableLanguages = envRes.value.installed_langs;
    }
  }

  if (langsRes.status === "fulfilled" && Array.isArray(langsRes.value)) {
    state.availableLanguages = langsRes.value;
  }

  if (histRes.status === "fulfilled" && Array.isArray(histRes.value)) {
    state.history = histRes.value;
  }

  renderKeyboardLegend();
  renderAll();
}

window.addEventListener("beforeunload", () => {
  for (const fn of unlisteners) {
    try {
      fn();
    } catch {
      // ignore
    }
  }
  clearInterval(timers.relTime);
});

window.addEventListener("DOMContentLoaded", () => {
  bootstrap().catch((rawErr) => {
    const err = normalizeError(rawErr);
    applySnapReadError(err);
  });
});
