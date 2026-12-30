import assert from "node:assert/strict";
import { describe, it } from "node:test";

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
} from "../src/utils.js";

function withMockDocument(fn) {
  const previous = globalThis.document;

  class MockNode {
    constructor(nodeType, nodeName) {
      this.nodeType = nodeType;
      this.nodeName = nodeName;
      this.childNodes = [];
      this.parentNode = null;
      this.attributes = new Map();
      this.dataset = {};
      this.className = "";
      this.textContent = "";
      const classes = new Set();
      this.classList = {
        add: (...names) => names.forEach((n) => classes.add(n)),
        contains: (n) => classes.has(n),
      };
    }
    get firstChild() {
      return this.childNodes[0] ?? null;
    }
    appendChild(child) {
      child.parentNode = this;
      this.childNodes.push(child);
      return child;
    }
    removeChild(child) {
      const idx = this.childNodes.indexOf(child);
      if (idx === -1) throw new Error("Child not found");
      this.childNodes.splice(idx, 1);
      child.parentNode = null;
      return child;
    }
    setAttribute(key, value) {
      this.attributes.set(key, String(value));
    }
    getAttribute(key) {
      return this.attributes.get(key) ?? null;
    }
  }

  globalThis.document = {
    createElement: (tag) => new MockNode(1, tag.toUpperCase()),
    createElementNS: (ns, tag) => {
      const node = new MockNode(1, tag);
      node.namespaceURI = ns;
      return node;
    },
    createTextNode: (text) => {
      const node = new MockNode(3, "#text");
      node.textContent = String(text);
      return node;
    },
  };

  try {
    return fn(MockNode);
  } finally {
    if (previous === undefined) {
      delete globalThis.document;
    } else {
      globalThis.document = previous;
    }
  }
}

describe("constants", () => {
  it("exposes all 7 post-processing modes and lookup maps", () => {
    assert.deepEqual(
      POST_PROCESS_MODES.map((m) => m.id),
      [
        "auto",
        "raw",
        "single_line",
        "unwrap",
        "preserve_layout",
        "markdown_code",
        "markdown_table",
      ],
    );
    for (const mode of POST_PROCESS_MODES) {
      assert.equal(MODE_LABEL_MAP[mode.id], mode.fullLabel);
      assert.equal(MODE_SHORT_LABEL_MAP[mode.id], mode.label);
    }
    assert.deepEqual(HISTORY_LIMIT_OPTIONS, [10, 25, 50, 100]);
    assert.ok(Array.isArray(ICONS.check) && ICONS.check.length > 0);
  });
});

describe("detectIsMac", () => {
  it("recognizes macOS and darwin hints case-insensitively", () => {
    assert.equal(detectIsMac("macos"), true);
    assert.equal(detectIsMac("MacIntel"), true);
    assert.equal(detectIsMac("Darwin"), true);
    assert.equal(detectIsMac("linux"), false);
    assert.equal(detectIsMac("windows"), false);
    assert.equal(detectIsMac("Win32"), false);
  });

  it("falls back to navigator when osHint is omitted or empty", () => {
    assert.equal(typeof detectIsMac(), "boolean");
    assert.equal(typeof detectIsMac(""), "boolean");
  });

  it("returns false when navigator is unavailable (e.g. Node 20)", () => {
    const prev = Object.getOwnPropertyDescriptor(globalThis, "navigator");
    Object.defineProperty(globalThis, "navigator", {
      value: undefined,
      configurable: true,
    });
    try {
      assert.equal(detectIsMac(), false);
      assert.equal(detectIsMac(""), false);
    } finally {
      if (prev) {
        Object.defineProperty(globalThis, "navigator", prev);
      } else {
        delete globalThis.navigator;
      }
    }
  });
});

describe("formatShortcutTokens & formatShortcutText", () => {
  it("formats macOS keycaps cleanly", () => {
    assert.deepEqual(
      formatShortcutTokens("CommandOrControl+Shift+X", true),
      ["⌘", "⇧", "X"],
    );
    assert.equal(formatShortcutText("CommandOrControl+Shift+X", true), "⌘⇧X");
    assert.deepEqual(
      formatShortcutTokens("CmdOrCtrl+Alt+Option+Ctrl+Enter", true),
      ["⌘", "⌥", "⌥", "⌃", "↩"],
    );
    assert.deepEqual(
      formatShortcutTokens("Command+Meta+Super+Backspace", true),
      ["⌘", "⌘", "⌘", "⌫"],
    );
    assert.deepEqual(
      formatShortcutTokens("Shift+Delete+Tab+Return+Esc", true),
      ["⇧", "⌦", "⇥", "↩", "Esc"],
    );
    assert.deepEqual(
      formatShortcutTokens("ArrowUp+ArrowDown+ArrowLeft+ArrowRight", true),
      ["↑", "↓", "←", "→"],
    );
  });

  it("formats Windows/Linux keycaps cleanly", () => {
    assert.deepEqual(
      formatShortcutTokens("CommandOrControl+Shift+x", false),
      ["Ctrl", "Shift", "X"],
    );
    assert.equal(
      formatShortcutText("CommandOrControl+Shift+X", false),
      "Ctrl+Shift+X",
    );
    assert.deepEqual(
      formatShortcutTokens("Cmd+Super+Meta+Option+Enter+Delete+Backspace", false),
      ["Super", "Super", "Super", "Alt", "Enter", "Del", "Backspace"],
    );
    assert.deepEqual(
      formatShortcutTokens("Ctrl+Comma+Period+Slash+Backslash+Minus+Equal+Plus", false),
      ["Ctrl", ",", ".", "/", "\\", "-", "=", "+"],
    );
  });

  it("normalizes function keys, spaces, unknown tokens, and empty input", () => {
    assert.deepEqual(formatShortcutTokens("Ctrl+f12", false), ["Ctrl", "F12"]);
    assert.deepEqual(formatShortcutTokens(" cmd + shift + space ", true), [
      "⌘",
      "⇧",
      "Space",
    ]);
    assert.deepEqual(formatShortcutTokens("Ctrl+Home", false), ["Ctrl", "Home"]);
    assert.deepEqual(formatShortcutTokens("", true), []);
    assert.deepEqual(formatShortcutTokens(null, false), []);
    assert.deepEqual(formatShortcutTokens(undefined, false), []);
    assert.equal(formatShortcutText("", true), "None");
    assert.equal(formatShortcutText(null, false), "None");
  });
});

describe("keyboardEventToAccelerator", () => {
  it("returns null for modifier-only key events", () => {
    for (const key of [
      "Control",
      "Shift",
      "Alt",
      "Meta",
      "AltGraph",
      "CapsLock",
      "NumLock",
      "ScrollLock",
      "OS",
    ]) {
      assert.equal(
        keyboardEventToAccelerator({ key, code: `${key}Left` }, true),
        null,
      );
    }
  });

  it("maps macOS Meta to CommandOrControl and Control to Control", () => {
    assert.deepEqual(
      keyboardEventToAccelerator(
        { key: "x", code: "KeyX", metaKey: true, shiftKey: true },
        true,
      ),
      { accelerator: "CommandOrControl+Shift+X" },
    );
    assert.deepEqual(
      keyboardEventToAccelerator(
        { key: "k", code: "KeyK", ctrlKey: true, altKey: true },
        true,
      ),
      { accelerator: "Control+Alt+K" },
    );
  });

  it("maps non-macOS Ctrl to CommandOrControl and Meta to Super", () => {
    assert.deepEqual(
      keyboardEventToAccelerator(
        { key: "x", code: "KeyX", ctrlKey: true, shiftKey: true },
        false,
      ),
      { accelerator: "CommandOrControl+Shift+X" },
    );
    assert.deepEqual(
      keyboardEventToAccelerator(
        { key: "5", code: "Digit5", metaKey: true, altKey: true },
        false,
      ),
      { accelerator: "Super+Alt+5" },
    );
  });

  it("handles function keys, mapped codes, and single-character fallback", () => {
    assert.deepEqual(
      keyboardEventToAccelerator(
        { key: "F12", code: "F12", shiftKey: true },
        false,
      ),
      { accelerator: "Shift+F12" },
    );
    assert.deepEqual(
      keyboardEventToAccelerator(
        { key: " ", code: "Space", altKey: true },
        false,
      ),
      { accelerator: "Alt+Space" },
    );
    assert.deepEqual(
      keyboardEventToAccelerator(
        { key: ",", code: "Comma", ctrlKey: true },
        false,
      ),
      { accelerator: "CommandOrControl+," },
    );
    assert.deepEqual(
      keyboardEventToAccelerator({ key: "a", code: "", ctrlKey: true }, false),
      { accelerator: "CommandOrControl+A" },
    );
  });

  it("rejects missing modifiers, Shift-only non-function keys, and unsupported keys", () => {
    const noMod = keyboardEventToAccelerator({ key: "x", code: "KeyX" }, false);
    assert.match(noMod.error, /at least one modifier/i);

    const shiftOnly = keyboardEventToAccelerator(
      { key: "X", code: "KeyX", shiftKey: true },
      false,
    );
    assert.match(shiftOnly.error, /alongside Shift/i);

    const unsupported = keyboardEventToAccelerator(
      { key: "Escape", code: "Escape", ctrlKey: true },
      false,
    );
    assert.match(unsupported.error, /Unsupported key/i);
  });
});

describe("joinLines", () => {
  it("handles empty inputs", () => {
    assert.equal(joinLines(""), "");
    assert.equal(joinLines(null), "");
    assert.equal(joinLines(undefined), "");
  });

  it("joins soft-wrapped lines while preserving blank-line paragraph breaks", () => {
    const input = "  hello world  \r\n  from snapread \r\n\r\nsecond\rparagraph";
    assert.equal(joinLines(input), "hello world from snapread\n\nsecond paragraph");
  });

  it("de-hyphenates lowercase word wraps across lines", () => {
    assert.equal(joinLines("hyphen-\nated word"), "hyphenated word");
    assert.equal(joinLines("multi-\nLine stay"), "multi- Line stay");
    assert.equal(joinLines("first\n\n\n\nsecond"), "first\n\nsecond");
  });
});

describe("trimLines", () => {
  it("handles empty inputs", () => {
    assert.equal(trimLines(""), "");
    assert.equal(trimLines(null), "");
    assert.equal(trimLines(undefined), "");
  });

  it("strips trailing whitespace and edge blank lines while keeping indentation", () => {
    const input = "\r\n   \r\n  const x = 1;   \t\r\n\r\n    return x;  \r\n  \t \r\n";
    assert.equal(trimLines(input), "  const x = 1;\n\n    return x;");
  });

  it("returns empty string for whitespace-only input", () => {
    assert.equal(trimLines("   \n\t\n  "), "");
  });
});

describe("countWords & countChars", () => {
  it("counts words and characters accurately including edge cases", () => {
    assert.equal(countWords(""), 0);
    assert.equal(countWords("   \t\n  "), 0);
    assert.equal(countWords(null), 0);
    assert.equal(countWords("one"), 1);
    assert.equal(countWords("  one\ttwo\nthree   four "), 4);

    assert.equal(countChars(""), 0);
    assert.equal(countChars(null), 0);
    assert.equal(countChars(undefined), 0);
    assert.equal(countChars("ab cd\n"), 6);
  });
});

describe("formatRelativeTime", () => {
  const base = 1_750_000_000_000;

  it("handles invalid and boundary timestamps", () => {
    assert.equal(formatRelativeTime(NaN, base), "");
    assert.equal(formatRelativeTime(Infinity, base), "");
    assert.equal(formatRelativeTime(0, base), "");
    assert.equal(formatRelativeTime(-1000, base), "");
    assert.equal(formatRelativeTime(base + 5000, base), "just now");
    assert.equal(formatRelativeTime(base - 9000, base), "just now");
  });

  it("formats seconds, minutes, hours, days, and older dates", () => {
    assert.equal(formatRelativeTime(base - 15_000, base), "15s ago");
    assert.equal(formatRelativeTime(base - 5 * 60_000, base), "5m ago");
    assert.equal(formatRelativeTime(base - 3 * 3_600_000, base), "3h ago");
    assert.equal(formatRelativeTime(base - 2 * 86_400_000, base), "2d ago");
    const older = formatRelativeTime(base - 14 * 86_400_000, base);
    assert.ok(older.length > 0 && !older.endsWith("ago"), `unexpected date: ${older}`);
  });
});

describe("formatDuration & formatConfidence", () => {
  it("formats durations in ms and seconds", () => {
    assert.equal(formatDuration(NaN), "");
    assert.equal(formatDuration(-1), "");
    assert.equal(formatDuration(0), "0ms");
    assert.equal(formatDuration(42.6), "43ms");
    assert.equal(formatDuration(999), "999ms");
    assert.equal(formatDuration(1000), "1.00s");
    assert.equal(formatDuration(2345), "2.35s");
  });

  it("formats confidence fractions and percentages with clamping", () => {
    assert.equal(formatConfidence(NaN), "");
    assert.equal(formatConfidence(-0.2), "");
    assert.equal(formatConfidence(0), "0%");
    assert.equal(formatConfidence(0.854), "85%");
    assert.equal(formatConfidence(1), "100%");
    assert.equal(formatConfidence(87.6), "88%");
    assert.equal(formatConfidence(142), "100%");
  });
});

describe("singleLinePreview", () => {
  it("collapses whitespace and truncates with ellipsis", () => {
    assert.equal(singleLinePreview(null), "");
    assert.equal(singleLinePreview("  hello\n\tworld  "), "hello world");
    assert.equal(singleLinePreview("abcdef", 6), "abcdef");
    assert.equal(singleLinePreview("abcdefg", 6), "abcde…");
  });
});

describe("isSafeImageDataUrl", () => {
  it("allows valid raster base64 data URLs", () => {
    assert.equal(isSafeImageDataUrl("data:image/png;base64,iVBORw0KGgo="), true);
    assert.equal(isSafeImageDataUrl("data:image/jpeg;base64,/9j/4AAQ"), true);
    assert.equal(isSafeImageDataUrl("data:image/jpg;base64,ABCD1234+/=="), true);
    assert.equal(isSafeImageDataUrl("data:image/webp;base64,UklGRg=="), true);
    assert.equal(isSafeImageDataUrl("data:image/gif;base64,R0lGODlh"), true);
    assert.equal(
      isSafeImageDataUrl("  data:image/png;base64,AAAA  "),
      true,
    );
  });

  it("rejects XSS vectors, SVG data URLs, remote URLs, and malformed values", () => {
    const rejected = [
      "javascript:alert(1)",
      "JAVASCRIPT:alert(1)",
      "data:text/html,<script>alert(1)</script>",
      "data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==",
      "data:image/svg+xml;base64,PHN2Zy8+",
      "data:image/svg+xml,<svg onload=alert(1)>",
      "data:image/png;base64,",
      "data:image/png;base64,AAA!BBB",
      "data:image/png;utf8,notbase64",
      "https://example.com/image.png",
      "http://localhost/image.png",
      "file:///tmp/capture.png",
      "",
      null,
      undefined,
      42,
      {},
    ];
    for (const candidate of rejected) {
      assert.equal(
        isSafeImageDataUrl(candidate),
        false,
        `expected rejection for ${String(candidate)}`,
      );
    }
  });
});

describe("normalizeError", () => {
  it("preserves structured SnapReadError objects", () => {
    const raw = {
      kind: "clipboard_failed",
      message: "Clipboard locked",
      detail: "busy",
      install_hint: "brew install xclip",
      text: "kept OCR text",
    };
    assert.deepEqual(normalizeError(raw), raw);
  });

  it("fills non-string optional SnapReadError fields with null", () => {
    assert.deepEqual(
      normalizeError({
        kind: "timeout",
        message: "Timed out",
        detail: 123,
        install_hint: false,
        text: {},
      }),
      {
        kind: "timeout",
        message: "Timed out",
        detail: null,
        install_hint: null,
        text: null,
      },
    );
  });

  it("normalizes Error instances, generic objects, circular objects, and primitives", () => {
    const err = new Error("boom");
    const normalizedErr = normalizeError(err);
    assert.equal(normalizedErr.kind, "internal");
    assert.equal(normalizedErr.message, "boom");
    assert.ok(typeof normalizedErr.detail === "string" && normalizedErr.detail.includes("boom"));

    const plainObj = normalizeError({ code: 500 });
    assert.equal(plainObj.kind, "internal");
    assert.equal(plainObj.message, "Unexpected error from backend.");
    assert.match(plainObj.detail, /"code": 500/);

    const circular = {};
    circular.self = circular;
    const normCircular = normalizeError(circular);
    assert.equal(normCircular.kind, "internal");
    assert.equal(normCircular.message, "[object Object]");

    assert.deepEqual(normalizeError("plain failure"), {
      kind: "internal",
      message: "plain failure",
      detail: null,
      install_hint: null,
      text: null,
    });
    assert.deepEqual(normalizeError(null), {
      kind: "internal",
      message: "Unknown error occurred.",
      detail: null,
      install_hint: null,
      text: null,
    });
  });
});

describe("safe DOM helpers", () => {
  it("builds elements with textContent, ignores lowercase on* handlers, and clears children", () => {
    withMockDocument(() => {
      const child = el("span", { text: "inner" });
      const node = el(
        "button",
        {
          className: "btn",
          type: "button",
          title: "Click me",
          disabled: true,
          hidden: false,
          onclick: "alert(1)",
          dataset: { mode: "raw", skip: null },
          "aria-pressed": "true",
        },
        [child, " label", null, false, 7],
      );

      assert.equal(node.className, "btn");
      assert.equal(node.getAttribute("type"), "button");
      assert.equal(node.getAttribute("title"), "Click me");
      assert.equal(node.disabled, true);
      assert.equal(node.hidden, undefined);
      assert.equal(node.getAttribute("onclick"), null);
      assert.deepEqual(node.dataset, { mode: "raw" });
      assert.equal(node.getAttribute("aria-pressed"), "true");
      assert.equal(node.childNodes.length, 3);
      assert.equal(node.childNodes[0].textContent, "inner");
      assert.equal(node.childNodes[1].textContent, " label");
      assert.equal(node.childNodes[2].textContent, "7");

      clearNode(node);
      assert.equal(node.childNodes.length, 0);
      clearNode(null);
    });
  });

  it("creates monochrome stroke SVG icons without innerHTML", () => {
    withMockDocument(() => {
      const icon = svgIcon(ICONS.copy, 16);
      assert.equal(icon.namespaceURI, "http://www.w3.org/2000/svg");
      assert.equal(icon.getAttribute("width"), "16");
      assert.equal(icon.getAttribute("height"), "16");
      assert.equal(icon.getAttribute("aria-hidden"), "true");
      assert.equal(icon.classList.contains("icon"), true);
      assert.equal(icon.childNodes.length, 2);
      assert.equal(icon.childNodes[0].nodeName, "rect");
      assert.equal(icon.childNodes[1].nodeName, "path");
    });
  });
});
