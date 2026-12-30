import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  VALID_PHASES,
  createInitialState,
  isCaptureActive,
  setPhase,
} from "../src/state.js";

describe("VALID_PHASES", () => {
  it("contains exactly the 7 capture phase states from the contract", () => {
    assert.deepEqual(
      [...VALID_PHASES],
      [
        "idle",
        "selecting",
        "recognizing",
        "copied",
        "cancelled",
        "empty",
        "error",
      ],
    );
  });
});

describe("createInitialState", () => {
  it("returns fresh, independent default state objects on every call", () => {
    const a = createInitialState();
    const b = createInitialState();

    assert.notEqual(a, b);
    assert.notEqual(a.settings, b.settings);
    assert.notEqual(a.history, b.history);
    assert.notEqual(a.shortcutStatus, b.shortcutStatus);
    assert.notEqual(a.availableLanguages, b.availableLanguages);

    a.settings.lang = "jpn";
    a.history.push({ id: "1" });
    a.availableLanguages.push("jpn");
    assert.equal(b.settings.lang, "eng");
    assert.deepEqual(b.history, []);
    assert.deepEqual(b.availableLanguages, []);
  });

  it("initializes expected defaults for SnapRead v0.2 UI state", () => {
    const state = createInitialState();
    assert.equal(state.phase, "idle");
    assert.equal(state.source, "button");
    assert.equal(state.statusMessage, "Ready");
    assert.equal(state.activeTab, "result");
    assert.equal(state.showDiagnostics, false);
    assert.equal(state.lastResult, null);
    assert.equal(state.editedText, "");
    assert.equal(state.activeMode, "auto");
    assert.equal(state.undoBuffer, null);
    assert.equal(state.lastError, null);
    assert.equal(state.shortcutError, null);
    assert.deepEqual(state.settings, {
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
    });
    assert.deepEqual(state.shortcutStatus, {
      shortcut: "",
      registered: false,
      error: null,
      wayland_caveat: false,
    });
    assert.equal(state.monoMode, true);
    assert.equal(state.recordingShortcut, false);
    assert.equal(state.recheckingEnv, false);
    assert.equal(state.reformatting, false);
    assert.equal(state.copyFeedbackActive, false);
    assert.equal(state.clipboardRecoveryPromoted, false);
    assert.equal(state.isMac, false);
  });
});

describe("isCaptureActive", () => {
  it("returns true only for selecting and recognizing", () => {
    assert.equal(isCaptureActive("selecting"), true);
    assert.equal(isCaptureActive("recognizing"), true);

    for (const phase of ["idle", "copied", "cancelled", "empty", "error", "", null, undefined]) {
      assert.equal(
        isCaptureActive(phase),
        false,
        `expected ${String(phase)} to be inactive`,
      );
    }
  });
});

describe("setPhase", () => {
  it("transitions across all valid phases and updates optional source/message", () => {
    const state = createInitialState();

    setPhase(state, "selecting", "hotkey", "Select a region on screen…");
    assert.equal(state.phase, "selecting");
    assert.equal(state.source, "hotkey");
    assert.equal(state.statusMessage, "Select a region on screen…");

    setPhase(state, "recognizing", null, "Reading text…");
    assert.equal(state.phase, "recognizing");
    assert.equal(state.source, "hotkey"); // preserved when null
    assert.equal(state.statusMessage, "Reading text…");

    setPhase(state, "copied", "tray");
    assert.equal(state.phase, "copied");
    assert.equal(state.source, "tray");
    assert.equal(state.statusMessage, "Reading text…"); // preserved when null

    setPhase(state, "cancelled", null, "");
    assert.equal(state.phase, "cancelled");
    assert.equal(state.statusMessage, ""); // empty string is still a string

    setPhase(state, "empty", "cli", "No text detected");
    assert.equal(state.phase, "empty");
    assert.equal(state.source, "cli");
    assert.equal(state.statusMessage, "No text detected");

    setPhase(state, "error", "button", "OCR failed");
    assert.equal(state.phase, "error");
    assert.equal(state.source, "button");
    assert.equal(state.statusMessage, "OCR failed");
  });

  it("falls back to idle for unknown or invalid phases", () => {
    const state = createInitialState();
    setPhase(state, "recognizing", "hotkey", "Working");

    for (const badPhase of ["bogus", "", null, undefined, 123]) {
      setPhase(state, badPhase);
      assert.equal(state.phase, "idle");
      assert.equal(state.source, "hotkey");
      assert.equal(state.statusMessage, "Working");
    }
  });

  it("never clears prior extracted text or lastResult during phase transitions", () => {
    const state = createInitialState();
    state.editedText = "important snippet";
    state.lastResult = { id: "r1", text: "important snippet" };

    setPhase(state, "selecting", "button", "Selecting");
    setPhase(state, "cancelled", "button", "Cancelled");
    setPhase(state, "error", "button", "Clipboard error");

    assert.equal(state.editedText, "important snippet");
    assert.deepEqual(state.lastResult, { id: "r1", text: "important snippet" });
  });
});
