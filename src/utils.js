/**
 * Shared constants, platform formatting, text transforms, and safe DOM helpers.
 * Zero innerHTML / outerHTML / eval usage for strict CSP safety.
 */

export const POST_PROCESS_MODES = [
  { id: "auto", label: "Auto", fullLabel: "Auto detect" },
  { id: "raw", label: "Raw", fullLabel: "Raw OCR output" },
  { id: "single_line", label: "Line", fullLabel: "Single line" },
  { id: "unwrap", label: "Unwrap", fullLabel: "Unwrap paragraphs" },
  { id: "preserve_layout", label: "Layout", fullLabel: "Preserve layout" },
  { id: "markdown_code", label: "Code", fullLabel: "Markdown code block" },
  { id: "markdown_table", label: "Table", fullLabel: "Markdown table" },
];

export const MODE_LABEL_MAP = Object.fromEntries(
  POST_PROCESS_MODES.map((m) => [m.id, m.fullLabel]),
);

export const MODE_SHORT_LABEL_MAP = Object.fromEntries(
  POST_PROCESS_MODES.map((m) => [m.id, m.label]),
);

export const HISTORY_LIMIT_OPTIONS = [10, 25, 50, 100];

const MOD_KEY_LABELS_MAC = {
  commandorcontrol: "⌘",
  cmdorctrl: "⌘",
  command: "⌘",
  cmd: "⌘",
  super: "⌘",
  meta: "⌘",
  control: "⌃",
  ctrl: "⌃",
  alt: "⌥",
  option: "⌥",
  shift: "⇧",
};

const MOD_KEY_LABELS_OTHER = {
  commandorcontrol: "Ctrl",
  cmdorctrl: "Ctrl",
  command: "Super",
  cmd: "Super",
  super: "Super",
  meta: "Super",
  control: "Ctrl",
  ctrl: "Ctrl",
  alt: "Alt",
  option: "Alt",
  shift: "Shift",
};

const KEY_DISPLAY_MAC = {
  enter: "↩",
  return: "↩",
  escape: "Esc",
  esc: "Esc",
  space: "Space",
  backspace: "⌫",
  delete: "⌦",
  tab: "⇥",
  arrowup: "↑",
  arrowdown: "↓",
  arrowleft: "←",
  arrowright: "→",
  comma: ",",
  period: ".",
  slash: "/",
  backslash: "\\",
  minus: "-",
  equal: "=",
  plus: "+",
};

const KEY_DISPLAY_OTHER = {
  enter: "Enter",
  return: "Enter",
  escape: "Esc",
  esc: "Esc",
  space: "Space",
  backspace: "Backspace",
  delete: "Del",
  tab: "Tab",
  arrowup: "↑",
  arrowdown: "↓",
  arrowleft: "←",
  arrowright: "→",
  comma: ",",
  period: ".",
  slash: "/",
  backslash: "\\",
  minus: "-",
  equal: "=",
  plus: "+",
};

const CODE_TO_ACCEL_KEY = {
  Space: "Space",
  Enter: "Enter",
  Tab: "Tab",
  Backspace: "Backspace",
  Delete: "Delete",
  ArrowUp: "ArrowUp",
  ArrowDown: "ArrowDown",
  ArrowLeft: "ArrowLeft",
  ArrowRight: "ArrowRight",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Backslash: "\\",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Semicolon: ";",
  Quote: "'",
  Backquote: "`",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  Insert: "Insert",
};

const MODIFIER_KEYS = new Set([
  "Control",
  "Shift",
  "Alt",
  "Meta",
  "AltGraph",
  "CapsLock",
  "NumLock",
  "ScrollLock",
  "OS",
]);

export function detectIsMac(osHint) {
  if (typeof osHint === "string" && osHint.length > 0) {
    const low = osHint.toLowerCase();
    return low.includes("mac") || low.includes("darwin");
  }
  if (typeof navigator === "undefined") {
    return false;
  }
  const platform =
    navigator.userAgentData?.platform ||
    navigator.platform ||
    navigator.userAgent ||
    "";
  return /mac/i.test(platform);
}

/**
 * Format a Tauri accelerator string (e.g. "CommandOrControl+Shift+X") into
 * platform-native display tokens (e.g. ["⌘", "⇧", "X"] or ["Ctrl", "Shift", "X"]).
 */
export function formatShortcutTokens(accelerator, isMac = detectIsMac()) {
  if (!accelerator || typeof accelerator !== "string") {
    return [];
  }
  const rawParts = accelerator
    .split("+")
    .map((p) => p.trim())
    .filter(Boolean);
  const modMap = isMac ? MOD_KEY_LABELS_MAC : MOD_KEY_LABELS_OTHER;
  const keyMap = isMac ? KEY_DISPLAY_MAC : KEY_DISPLAY_OTHER;

  return rawParts.map((part) => {
    const lower = part.toLowerCase();
    if (Object.hasOwn(modMap, lower)) {
      return modMap[lower];
    }
    if (Object.hasOwn(keyMap, lower)) {
      return keyMap[lower];
    }
    if (/^f\d{1,2}$/i.test(part)) {
      return part.toUpperCase();
    }
    if (part.length === 1) {
      return part.toUpperCase();
    }
    return part;
  });
}

export function formatShortcutText(accelerator, isMac = detectIsMac()) {
  const tokens = formatShortcutTokens(accelerator, isMac);
  if (tokens.length === 0) {
    return "None";
  }
  return isMac ? tokens.join("") : tokens.join("+");
}

/**
 * Convert a KeyboardEvent from the shortcut recorder into a Tauri accelerator
 * string, or return null if only modifiers were pressed.
 */
export function keyboardEventToAccelerator(event, isMac = detectIsMac()) {
  if (MODIFIER_KEYS.has(event.key)) {
    return null;
  }

  let keyName = "";
  if (typeof event.key === "string" && /^[a-zA-Z]$/.test(event.key)) {
    // Prefer layout-aware character for AZERTY/Dvorak/Colemak compatibility.
    keyName = event.key.toUpperCase();
  } else if (
    event.code &&
    event.code.startsWith("Key") &&
    event.code.length === 4
  ) {
    keyName = event.code.slice(3).toUpperCase();
  } else if (
    event.code &&
    event.code.startsWith("Digit") &&
    event.code.length === 6
  ) {
    keyName = event.code.slice(5);
  } else if (event.code && /^F([1-9]|1[0-9]|2[0-4])$/.test(event.code)) {
    keyName = event.code;
  } else if (event.code && Object.hasOwn(CODE_TO_ACCEL_KEY, event.code)) {
    keyName = CODE_TO_ACCEL_KEY[event.code];
  } else if (typeof event.key === "string" && event.key.length === 1) {
    keyName = event.key.toUpperCase();
  } else {
    return { error: `Unsupported key: ${event.key || event.code}` };
  }

  const mods = [];
  if (isMac) {
    if (event.metaKey) mods.push("CommandOrControl");
    if (event.ctrlKey) mods.push("Control");
    if (event.altKey) mods.push("Alt");
    if (event.shiftKey) mods.push("Shift");
  } else {
    if (event.ctrlKey) mods.push("CommandOrControl");
    if (event.metaKey) mods.push("Super");
    if (event.altKey) mods.push("Alt");
    if (event.shiftKey) mods.push("Shift");
  }

  if (mods.length === 0) {
    return {
      error: "Include at least one modifier (e.g. Cmd/Ctrl, Alt, or Shift).",
    };
  }

  const isFunctionKey = /^F\d+$/.test(keyName);
  if (mods.length === 1 && mods[0] === "Shift" && !isFunctionKey) {
    return {
      error: "Add Cmd/Ctrl or Alt alongside Shift so typing isn't intercepted.",
    };
  }

  return { accelerator: [...mods, keyName].join("+") };
}

/**
 * Join soft-wrapped lines into paragraphs while preserving blank-line breaks.
 */
export function joinLines(text) {
  if (!text) return "";
  const normalized = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  const blocks = normalized.split(/\n{2,}/);
  return blocks
    .map((block) =>
      block
        .split("\n")
        .map((line) => line.trim())
        .filter(Boolean)
        .reduce((acc, line) => {
          if (!acc) return line;
          if (acc.endsWith("-") && /^[a-z]/.test(line)) {
            return acc.slice(0, -1) + line;
          }
          return `${acc} ${line}`;
        }, ""),
    )
    .filter(Boolean)
    .join("\n\n");
}

/**
 * Trim trailing spaces on every line and remove leading/trailing blank lines.
 */
export function trimLines(text) {
  if (!text) return "";
  const lines = text
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .split("\n")
    .map((line) => line.replace(/[ \t]+$/g, ""));

  while (lines.length > 0 && lines[0].trim() === "") {
    lines.shift();
  }
  while (lines.length > 0 && lines[lines.length - 1].trim() === "") {
    lines.pop();
  }
  return lines.join("\n");
}

export function countWords(text) {
  if (!text || !text.trim()) return 0;
  return text.trim().split(/\s+/).length;
}

export function countChars(text) {
  if (!text) return 0;
  return text.length;
}

export function formatRelativeTime(timestampMs, nowMs = Date.now()) {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) return "";
  const diffSec = Math.max(0, Math.round((nowMs - timestampMs) / 1000));
  if (diffSec < 10) return "just now";
  if (diffSec < 60) return `${diffSec}s ago`;
  const diffMin = Math.round(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHr = Math.round(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h ago`;
  const diffDay = Math.round(diffHr / 24);
  if (diffDay < 7) return `${diffDay}d ago`;
  try {
    return new Date(timestampMs).toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
    });
  } catch {
    return "";
  }
}

export function formatDuration(durationMs) {
  if (!Number.isFinite(durationMs) || durationMs < 0) return "";
  if (durationMs < 1000) return `${Math.round(durationMs)}ms`;
  return `${(durationMs / 1000).toFixed(2)}s`;
}

export function formatConfidence(meanConfidence) {
  if (!Number.isFinite(meanConfidence) || meanConfidence < 0) return "";
  const pct = meanConfidence <= 1 ? meanConfidence * 100 : meanConfidence;
  return `${Math.round(Math.max(0, Math.min(100, pct)))}%`;
}

export function singleLinePreview(text, maxChars = 120) {
  const flat = String(text ?? "")
    .replace(/\s+/g, " ")
    .trim();
  if (flat.length <= maxChars) return flat;
  return `${flat.slice(0, maxChars - 1)}…`;
}

/**
 * Only allow base64/image data URLs for OCR thumbnails.
 */
export function isSafeImageDataUrl(url) {
  if (typeof url !== "string") return false;
  return /^data:image\/(png|jpeg|jpg|webp|gif);base64,[a-zA-Z0-9+/=]+$/.test(
    url.trim(),
  );
}

/**
 * Normalize any rejected value from Tauri invoke into the SnapReadError shape.
 */
export function normalizeError(raw) {
  if (raw && typeof raw === "object") {
    if (typeof raw.kind === "string" && typeof raw.message === "string") {
      return {
        kind: raw.kind,
        message: raw.message,
        detail: typeof raw.detail === "string" ? raw.detail : null,
        install_hint:
          typeof raw.install_hint === "string" ? raw.install_hint : null,
        text: typeof raw.text === "string" ? raw.text : null,
      };
    }
    if (typeof raw.message === "string") {
      return {
        kind: "internal",
        message: raw.message,
        detail: raw.stack || null,
        install_hint: null,
        text: null,
      };
    }
    try {
      return {
        kind: "internal",
        message: "Unexpected error from backend.",
        detail: JSON.stringify(raw, null, 2),
        install_hint: null,
        text: null,
      };
    } catch {
      // fall through
    }
  }

  return {
    kind: "internal",
    message: String(raw || "Unknown error occurred."),
    detail: null,
    install_hint: null,
    text: null,
  };
}

/**
 * Clear all child nodes safely (no innerHTML).
 */
export function clearNode(node) {
  if (!node) return;
  while (node.firstChild) {
    node.removeChild(node.firstChild);
  }
}

/**
 * Safe DOM element builder using textContent / explicit attributes only.
 */
export function el(tag, attrs = null, children = []) {
  const node = document.createElement(tag);
  if (attrs) {
    for (const [key, value] of Object.entries(attrs)) {
      if (value === undefined || value === null || value === false) continue;
      if (key === "className") {
        node.className = value;
      } else if (key === "text") {
        node.textContent = String(value);
      } else if (key === "dataset" && typeof value === "object") {
        for (const [dKey, dVal] of Object.entries(value)) {
          if (dVal !== undefined && dVal !== null) {
            node.dataset[dKey] = String(dVal);
          }
        }
      } else if (key === "disabled" || key === "checked" || key === "hidden") {
        node[key] = Boolean(value);
      } else if (key === "type" || key === "value" || key === "title") {
        node.setAttribute(key, String(value));
      } else if (!key.toLowerCase().startsWith("on")) {
        node.setAttribute(key, value === true ? "" : String(value));
      }
    }
  }

  const list = Array.isArray(children) ? children : [children];
  for (const child of list) {
    if (child === null || child === undefined || child === false) continue;
    if (typeof child === "string" || typeof child === "number") {
      node.appendChild(document.createTextNode(String(child)));
    } else {
      node.appendChild(child);
    }
  }
  return node;
}

const SVG_NS = "http://www.w3.org/2000/svg";

/**
 * Create a tiny monochrome stroke SVG icon without innerHTML.
 */
export function svgIcon(paths, size = 14) {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("width", String(size));
  svg.setAttribute("height", String(size));
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "1.9");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("icon");

  for (const spec of paths) {
    const child = document.createElementNS(SVG_NS, spec.tag || "path");
    for (const [attr, val] of Object.entries(spec)) {
      if (attr !== "tag") {
        child.setAttribute(attr, String(val));
      }
    }
    svg.appendChild(child);
  }
  return svg;
}

const LANG_NAMES = {
  eng: "English",
  deu: "German",
  fra: "French",
  spa: "Spanish",
  ita: "Italian",
  por: "Portuguese",
  nld: "Dutch",
  pol: "Polish",
  rus: "Russian",
  ukr: "Ukrainian",
  jpn: "Japanese",
  kor: "Korean",
  chi_sim: "Chinese (Simp)",
  chi_tra: "Chinese (Trad)",
  ara: "Arabic",
  hin: "Hindi",
  tur: "Turkish",
  vie: "Vietnamese",
  tha: "Thai",
  swe: "Swedish",
  nor: "Norwegian",
  dan: "Danish",
  fin: "Finnish",
  osd: "OSD",
};

export function formatLanguageName(code) {
  if (!code || typeof code !== "string") return "";
  return Object.hasOwn(LANG_NAMES, code) ? LANG_NAMES[code] : code;
}

export const ICONS = {
  check: [{ d: "M20 6 9 17l-5-5" }],
  copy: [
    { tag: "rect", x: 9, y: 9, width: 12, height: 12, rx: 2 },
    { d: "M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" },
  ],
  trash: [
    { d: "M3 6h18" },
    { d: "M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2" },
    { d: "M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" },
  ],
};
