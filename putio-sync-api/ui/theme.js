// Appearance (feature 012; density, Tasks/53; text size and motion, Tasks/55): a classic
// script in <head>, so the saved choices are on
// <html> before the first paint. Pages use window.appearance; nothing reaches the daemon.
(function () {
  var KEY = "putio-sync.appearance";
  var MODES = ["system", "light", "dark"];
  var ACCENTS = ["blue", "indigo", "teal", "green", "orange", "pink", "graphite"];
  var DENSITIES = ["comfortable", "compact"];
  var TEXT_SIZES = ["default", "large", "larger"];
  var MOTIONS = ["system", "reduced"];
  var root = document.documentElement;
  var current = { mode: "system", accent: "blue", density: "comfortable", text: "default", motion: "system" };

  function clean(v) {
    v = v || {};
    return {
      mode: MODES.indexOf(v.mode) >= 0 ? v.mode : "system",
      accent: ACCENTS.indexOf(v.accent) >= 0 ? v.accent : "blue",
      density: DENSITIES.indexOf(v.density) >= 0 ? v.density : "comfortable",
      text: TEXT_SIZES.indexOf(v.text) >= 0 ? v.text : "default",
      motion: MOTIONS.indexOf(v.motion) >= 0 ? v.motion : "system",
    };
  }

  function apply() {
    if (current.mode === "system") root.removeAttribute("data-mode");
    else root.setAttribute("data-mode", current.mode);
    if (current.accent === "blue") root.removeAttribute("data-accent");
    else root.setAttribute("data-accent", current.accent);
    if (current.density === "comfortable") root.removeAttribute("data-density");
    else root.setAttribute("data-density", current.density);
    if (current.text === "default") root.removeAttribute("data-text");
    else root.setAttribute("data-text", current.text);
    if (current.motion === "system") root.removeAttribute("data-motion");
    else root.setAttribute("data-motion", current.motion);
  }

  try {
    current = clean(JSON.parse(window.localStorage.getItem(KEY)));
  } catch (e) {
    // storage blocked or unreadable: defaults
  }
  apply();

  window.appearance = {
    MODES: MODES,
    ACCENTS: ACCENTS,
    DENSITIES: DENSITIES,
    TEXT_SIZES: TEXT_SIZES,
    MOTIONS: MOTIONS,
    get: function () {
      return { mode: current.mode, accent: current.accent, density: current.density, text: current.text, motion: current.motion };
    },
    set: function (change) {
      current = clean(Object.assign({}, current, change));
      apply();
      try {
        window.localStorage.setItem(KEY, JSON.stringify(current));
      } catch (e) {
        // not remembered, still applied
      }
      document.dispatchEvent(new CustomEvent("appearancechange", { detail: window.appearance.get() }));
    },
  };
})();
