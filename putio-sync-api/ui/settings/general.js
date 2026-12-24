// General section (feature 046): appearance in this browser (feature 012), which credentials
// are set, the update check (feature 055), and showing the page tours again (feature 014).

import { get } from "../api.js";
import { h, toast } from "../app.js";
import * as display from "../display.js";
import { LANGUAGES, choice, nativeName, setLanguage } from "../i18n.js";
import { groupCard } from "./form.js";
import { profileCard } from "./profile.js";
import { resetSeen, store } from "../tour.js";

const UPDATES = { id: "updates", key: "updates", title: "Updates" };
const CHECK = ["check", "Check for updates", "Asks GitHub once a day for a newer release; nothing about this install is sent", "b"];
const AUTO_INSTALL = ["auto_install", "Install updates automatically", "Waits until no transfer is running, then updates and restarts putio-sync", "b"];
const PUTIO_AUTH = { token: "OAuth token set", app_password: "app password set", none: "not set" };
const MODE_NAMES = { system: "System", light: "Light", dark: "Dark" };
const DENSITY_NAMES = { comfortable: "Comfortable", compact: "Compact" };
const TEXT_NAMES = { default: "Default", large: "Large", larger: "Larger" };
const MOTION_NAMES = { system: "System", reduced: "Reduced" };
const CONTRAST_NAMES = { system: "System", standard: "Standard", more: "More" };

/** The groups whose fields the settings catalog lists (061); both update fields, as either may show */
export const groups = [{ ...UPDATES, fields: [CHECK, AUTO_INSTALL] }];
export const cards = (ctx) => [appearance(ctx), displayFormats(ctx), language(), profileCard(ctx), credentials(ctx), updates(ctx), tours()];

/** The update settings. Only an install that replaces itself can update automatically
 * (US4); elsewhere a save keeps auto_install as it is. */
function updates(ctx) {
  const slot = h("div");
  get("/update")
    .then((u) => u.channel.mode === "swap", () => false)
    .then((swap) => ctx.alive() && slot.replaceWith(groupCard({ ...UPDATES, fields: swap ? [CHECK, AUTO_INSTALL] : [CHECK] }, ctx)));
  return slot;
}

/** Mode and accent radios; a change applies at once and is saved in this browser. */
function appearance(ctx) {
  const { MODES, ACCENTS, DENSITIES, TEXT_SIZES, MOTIONS, CONTRASTS } = window.appearance;
  const radio = (name, value, label, attrs = {}) =>
    h("label", attrs, h("input", { type: "radio", name, value, onchange: () => window.appearance.set({ [name]: value }) }), h("span", { text: label }));
  const form = h(
    "form",
    { class: "appearance-grid", onsubmit: (ev) => ev.preventDefault() },
    h("fieldset", { class: "choice" }, h("legend", { text: "Mode" }), h("div", { class: "seg-control" }, MODES.map((m) => radio("mode", m, MODE_NAMES[m])))),
    h("fieldset", { class: "choice" }, h("legend", { text: "Density" }), h("div", { class: "seg-control" }, DENSITIES.map((d) => radio("density", d, DENSITY_NAMES[d])))),
    h("fieldset", { class: "choice" }, h("legend", { text: "Text size" }), h("div", { class: "seg-control" }, TEXT_SIZES.map((t) => radio("text", t, TEXT_NAMES[t])))),
    h("fieldset", { class: "choice" }, h("legend", { text: "Motion" }), h("div", { class: "seg-control" }, MOTIONS.map((m) => radio("motion", m, MOTION_NAMES[m])))),
    h("fieldset", { class: "choice" }, h("legend", { text: "Contrast" }), h("div", { class: "seg-control" }, CONTRASTS.map((c) => radio("contrast", c, CONTRAST_NAMES[c])))),
    h("fieldset", { class: "choice swatches" }, h("legend", { text: "Accent" }), ACCENTS.map((a) => radio("accent", a, a[0].toUpperCase() + a.slice(1), { dataset: { accent: a } }))),
  );
  const sync = () => {
    const now = window.appearance.get();
    for (const input of form.querySelectorAll("input")) input.checked = now[input.name] === input.value;
  };
  sync();
  document.addEventListener("appearancechange", sync);
  ctx.cleanup.push(() => document.removeEventListener("appearancechange", sync));
  return h("section", { class: "card", id: "card-appearance" }, h("h2", { text: "Appearance" }), form, h("p", { class: "muted spaced", text: "Saved in this browser only." }));
}

const DISPLAY_CHOICES = [
  ["clock", "Clock", { auto: "Automatic", 12: "12-hour", 24: "24-hour" }],
  ["date", "Date", { auto: "Automatic", iso: "2026-12-23" }],
  ["size", "File sizes", { binary: "1024 (1.5 KB)", decimal: "1000 (1.5 kB)" }],
];

/** Clock, date and file-size formats (Tasks/51); a change is saved in this browser and shows on the next render or poll */
function displayFormats(ctx) {
  const form = h(
    "form",
    { class: "appearance-grid", onsubmit: (ev) => ev.preventDefault() },
    DISPLAY_CHOICES.map(([name, title, labels]) =>
      h(
        "fieldset",
        { class: "choice" },
        h("legend", { text: title }),
        h(
          "div",
          { class: "seg-control" },
          display.CHOICES[name].map((value) =>
            h("label", {}, h("input", { type: "radio", name, value, onchange: () => display.set({ [name]: value }) }), h("span", { text: labels[value] })),
          ),
        ),
      ),
    ),
  );
  const sync = () => {
    const now = display.get();
    for (const input of form.querySelectorAll("input")) input.checked = now[input.name] === input.value;
  };
  sync();
  document.addEventListener("displaychange", sync);
  ctx.cleanup.push(() => document.removeEventListener("displaychange", sync));
  return h("section", { class: "card", id: "card-display" }, h("h2", { text: "Display" }), form, h("p", { class: "muted spaced", text: "Saved in this browser only." }));
}

/** The UI's language (feature 051): Automatic is the config's `[ui] language`, then the browser's (060); a change applies at once */
function language() {
  const option = (code) => h("option", { value: code, translate: "no", lang: code, text: nativeName(code) });
  const select = h(
    "select",
    { id: "ui-language", onchange: async () => (await setLanguage(select.value)) || toast("Couldn't load that language", "error", "The page stays in English.") },
    h("option", { value: "", text: "Automatic" }),
    ["en", ...LANGUAGES].map(option),
  );
  select.value = choice();
  return h(
    "section",
    { class: "card", id: "card-language" },
    h("h2", { text: "Language" }),
    h("label", { class: "field" }, h("span", { text: "Language" }), select),
    h("p", { class: "muted spaced", text: "Saved in this browser only. Machine-translated; names, paths and messages from the daemon stay as they are." }),
  );
}

/** Which credentials are set; their values are never shown */
function credentials(ctx) {
  const list = h("dl", { class: "kv" }, h("dt", { text: "Put.io" }), h("dd", { class: "muted", text: "…" }));
  get("/status")
    .then((s) => {
      if (!ctx.alive()) return;
      const auth = (s && s.auth) || {};
      list.replaceChildren(
        h("dt", { text: "Put.io" }),
        h("dd", { text: PUTIO_AUTH[auth.putio] || "unknown" }),
        h("dt", { text: "API token" }),
        h("dd", { text: auth.api_token ? "set" : "not set" }),
      );
    })
    .catch(() => {
      if (ctx.alive()) list.lastChild.textContent = "unknown";
    });
  return h(
    "section",
    { class: "card", id: "card-credentials" },
    h("h2", { text: "Credentials" }),
    list,
    h("p", { class: "muted spaced", text: "Tokens and passwords are never shown here. Change them in the config file or environment." }),
  );
}

/** Page tours (feature 014): forget which were seen, and show this page's at once */
function tours() {
  const again = async () => {
    resetSeen(store());
    toast("Tours will show again", "ok", "Each page shows its tour the next time you open it.");
    const ui = await import("../tour_ui.js");
    ui.start("settings", { force: true });
  };
  return h(
    "section",
    { class: "card", id: "card-tours" },
    h("h2", { text: "Tours and help" }),
    h("p", { class: "muted", text: "Each page shows a short tour the first time you open it. The ? next to a heading explains that group of settings." }),
    h("button", { type: "button", class: "btn spaced", onclick: again }, "Show the tours again"),
    h("p", { class: "muted spaced", text: "Saved in this browser only." }),
  );
}
