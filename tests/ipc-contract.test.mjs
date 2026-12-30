import assert from "node:assert/strict";
import { afterEach, describe, it } from "node:test";

import {
  EVENTS,
  cancelCapture,
  captureAndOcr,
  captureScreenText,
  checkEnvironment,
  clearHistory,
  copyText,
  defaultShortcut,
  deleteHistoryItem,
  getHistory,
  getSettings,
  invokeCommand,
  isTauriAvailable,
  listOcrLanguages,
  listenEvent,
  openPermissionSettings,
  reformatLastOcr,
  setShortcutPaused,
  updateSettings,
} from "../src/ipc.js";

// Verbatim Section 4 IPC & Event Contract from the SnapRead v0.2 master plan.
const EXPECTED_COMMANDS = [
  "capture_and_ocr",
  "capture_screen_text",
  "cancel_capture",
  "reformat_last_ocr",
  "copy_text",
  "default_shortcut",
  "get_settings",
  "update_settings",
  "set_shortcut_paused",
  "check_environment",
  "list_ocr_languages",
  "get_history",
  "delete_history_item",
  "clear_history",
  "open_permission_settings",
];

const EXPECTED_EVENTS = [
  "snapread://state",
  "snapread://result",
  "snapread://error",
  "snapread://shortcut",
];

const previousWindow = globalThis.window;

afterEach(() => {
  if (previousWindow === undefined) {
    delete globalThis.window;
  } else {
    globalThis.window = previousWindow;
  }
});

function installMockTauri() {
  const calls = [];
  const listeners = new Map();

  globalThis.window = {
    __TAURI__: {
      core: {
        invoke: async (name, args) => {
          calls.push({ name, args });
          return { ok: true, name, args };
        },
      },
      event: {
        listen: async (eventName, cb) => {
          listeners.set(eventName, cb);
          return () => {
            listeners.delete(eventName);
          };
        },
      },
    },
  };

  return { calls, listeners };
}

describe("IPC contract (15 commands, 4 events)", () => {
  it("exports all 4 verbatim event names", () => {
    assert.deepEqual(Object.values(EVENTS), EXPECTED_EVENTS);
    assert.equal(EVENTS.STATE, "snapread://state");
    assert.equal(EVENTS.RESULT, "snapread://result");
    assert.equal(EVENTS.ERROR, "snapread://error");
    assert.equal(EVENTS.SHORTCUT, "snapread://shortcut");
  });

  it("invokes all 15 commands with exact names and payload shapes", async () => {
    const { calls } = installMockTauri();
    assert.equal(isTauriAvailable(), true);

    await captureAndOcr();
    await captureAndOcr({
      lang: "eng",
      mode: "markdown_code",
      copyToClipboard: true,
      hideWindow: false,
    });
    await captureScreenText();
    await cancelCapture();
    await reformatLastOcr("markdown_table");
    await copyText("hello");
    await defaultShortcut();
    await getSettings();
    await updateSettings({ theme: "dark" });
    await setShortcutPaused(true);
    await checkEnvironment();
    await listOcrLanguages();
    await getHistory();
    await deleteHistoryItem("item-42");
    await clearHistory();
    await openPermissionSettings();

    const invokedNames = [...new Set(calls.map((c) => c.name))];
    assert.deepEqual(invokedNames, EXPECTED_COMMANDS);

    assert.deepEqual(calls[0], { name: "capture_and_ocr", args: {} });
    assert.deepEqual(calls[1], {
      name: "capture_and_ocr",
      args: {
        options: {
          lang: "eng",
          mode: "markdown_code",
          copyToClipboard: true,
          hideWindow: false,
        },
      },
    });
    assert.deepEqual(calls[2], { name: "capture_screen_text", args: undefined });
    assert.deepEqual(calls[3], { name: "cancel_capture", args: undefined });
    assert.deepEqual(calls[4], {
      name: "reformat_last_ocr",
      args: { mode: "markdown_table" },
    });
    assert.deepEqual(calls[5], { name: "copy_text", args: { text: "hello" } });
    assert.deepEqual(calls[6], { name: "default_shortcut", args: undefined });
    assert.deepEqual(calls[7], { name: "get_settings", args: undefined });
    assert.deepEqual(calls[8], {
      name: "update_settings",
      args: { settings: { theme: "dark" } },
    });
    assert.deepEqual(calls[9], {
      name: "set_shortcut_paused",
      args: { paused: true },
    });
    assert.deepEqual(calls[10], { name: "check_environment", args: undefined });
    assert.deepEqual(calls[11], { name: "list_ocr_languages", args: undefined });
    assert.deepEqual(calls[12], { name: "get_history", args: undefined });
    assert.deepEqual(calls[13], {
      name: "delete_history_item",
      args: { id: "item-42" },
    });
    assert.deepEqual(calls[14], { name: "clear_history", args: undefined });
    assert.deepEqual(calls[15], {
      name: "open_permission_settings",
      args: undefined,
    });
  });

  it("unwraps event.payload in listenEvent and returns working unlisten", async () => {
    const { listeners } = installMockTauri();
    const received = [];

    const unlisten = await listenEvent(EVENTS.RESULT, (payload) => {
      received.push(payload);
    });
    assert.equal(listeners.has(EVENTS.RESULT), true);

    listeners.get(EVENTS.RESULT)({ payload: { id: "abc", text: "ok" } });
    listeners.get(EVENTS.RESULT)(undefined);
    assert.deepEqual(received, [{ id: "abc", text: "ok" }, undefined]);

    unlisten();
    assert.equal(listeners.has(EVENTS.RESULT), false);
  });
});

describe("missing window.__TAURI__ handling", () => {
  it("reports unavailable and throws structured SnapReadError without crashing", () => {
    for (const stub of [{}, { __TAURI__: null }, { __TAURI__: {} }, { __TAURI__: { core: {} } }]) {
      globalThis.window = stub;
      assert.equal(isTauriAvailable(), false);
      assert.throws(
        () => invokeCommand("get_settings"),
        (err) => {
          assert.equal(err.kind, "internal");
          assert.match(err.message, /unavailable/i);
          assert.match(err.detail, /__TAURI__/);
          assert.equal(err.install_hint, null);
          assert.equal(err.text, null);
          return true;
        },
      );
    }
  });

  it("returns a safe no-op unlisten from listenEvent when event bridge is absent", async () => {
    for (const stub of [{}, { __TAURI__: { core: { invoke: async () => null } } }]) {
      globalThis.window = stub;
      const unlisten = await listenEvent(EVENTS.STATE, () => {
        throw new Error("should never fire");
      });
      assert.equal(typeof unlisten, "function");
      assert.doesNotThrow(() => unlisten());
    }
  });
});
