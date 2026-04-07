const { invoke } = window.__TAURI__.core;
const { register, isRegistered } = window.__TAURI__.globalShortcut;

let busy = false;

function setStatus(text) {
  document.querySelector("#status").textContent = text;
}

function setTextOutput(text) {
  document.querySelector("#last-text").value = text;
}

async function runCapture(source) {
  if (busy) {
    return;
  }

  busy = true;
  setStatus(`Capturing (${source})...`);

  try {
    const text = await invoke("capture_screen_text");
    setTextOutput(text);
    setStatus("Copied recognized text to clipboard");
  } catch (error) {
    const message = String(error);
    setTextOutput("");
    setStatus(`Error: ${message}`);
  } finally {
    busy = false;
  }
}

window.addEventListener("DOMContentLoaded", async () => {
  const captureNowButton = document.querySelector("#capture-now");
  captureNowButton.addEventListener("click", () => {
    runCapture("button");
  });

  try {
    const shortcut = await invoke("default_shortcut");
    document.querySelector("#shortcut-value").textContent = shortcut;

    const alreadyRegistered = await isRegistered(shortcut);
    if (!alreadyRegistered) {
      await register(shortcut, (event) => {
        if (event.state === "Pressed") {
          runCapture("hotkey");
        }
      });
    }

    setStatus("Ready");
  } catch (error) {
    setStatus(`Shortcut registration failed: ${String(error)}`);
  }
});
