(function applyInitialTheme() {
  var pref = "system";
  try {
    var stored = window.localStorage.getItem("snapread:theme");
    if (stored === "light" || stored === "dark" || stored === "system") {
      pref = stored;
    }
  } catch (_err) {
    pref = "system";
  }

  var resolved = pref;
  if (pref === "system") {
    var prefersDark = false;
    try {
      prefersDark =
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-color-scheme: dark)").matches;
    } catch (_err) {
      prefersDark = false;
    }
    resolved = prefersDark ? "dark" : "light";
  }

  var root = document.documentElement;
  root.dataset.theme = resolved;
  root.dataset.themePref = pref;
  try {
    var ua = (navigator.platform || navigator.userAgent || "").toLowerCase();
    root.dataset.platform =
      ua.indexOf("mac") !== -1 || ua.indexOf("darwin") !== -1 ? "mac" : "other";
  } catch (_err) {
    root.dataset.platform = "other";
  }
})();
