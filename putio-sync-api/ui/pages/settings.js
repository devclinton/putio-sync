// Settings (features 015, 046, 048): every settings card, in sections shown one at a time.
// `#/settings/<section>?field=<address>` opens a section and jumps to a field. All sections
// load at once, so the section list marks unsaved changes and problems anywhere; search uses
// the settings catalog (061), which the command palette shares. Notifications (030) loads
// when opened. Advanced fields are hidden per section until Show advanced is on. Each card
// heading has a ? that opens its help (014).

import { h, navigate, toastError } from "../app.js";
import { rank } from "../fuzzy.js";
import { entryText } from "../settings/catalog.js";
import { settingsCatalog } from "../settings/groups.js";
import { SECTIONS, fieldId, sectionOf, sectionOfKey, settingsHref } from "../settings/sections.js";
import { assistant, riskList } from "../settings/form.js";
import { attachHelp } from "../settings/help.js";
import { POLL_MS, noticeParts } from "../settings/reload.js";
import { settingsStatus } from "../api.js";
import * as general from "../settings/general.js";
import * as putio from "../settings/putio.js";
import * as downloads from "../settings/downloads.js";
import * as filters from "../settings/filters.js";
import * as integrations from "../settings/integrations.js";
import * as plugins from "../settings/plugins.js";
import * as media from "../settings/media.js";
import { advancedCards, networkCards } from "../settings/advanced.js";

const BUILD = { general: general.cards, putio: putio.cards, downloads: downloads.cards, rules: filters.cards, integrations: integrations.cards, plugins: plugins.cards, "media-server": media.cards, network: networkCards, advanced: advancedCards };
const LAZY = { notifications: () => import("../settings/notifications.js"), providers: () => import("../settings/providers.js"), "sign-in": () => import("../settings/signin.js") };
const ADV_KEY = "putio-sync.settings.advanced";

let seq = 0;
let page = null;

const stored = () => {
  try {
    return JSON.parse(localStorage.getItem(ADV_KEY)) || {};
  } catch {
    return {};
  }
};

export function mount(el, params) {
  const mine = ++seq;
  const state = {};
  const cardSection = Object.fromEntries(SECTIONS.flatMap((s) => s.cards.map(([id]) => [id, s.id])));
  const riskBox = h("section", { class: "card", role: "status", hidden: true });
  const reloadBox = h("section", { class: "notice reload-status", role: "status", "aria-live": "polite", hidden: true });
  let risks = [];
  let jumpTimer = 0;
  const ctx = {
    alive: () => mine === seq,
    saved: {},
    cleanup: [],
    report: (id, patch) => {
      state[id] = { ...state[id], ...patch };
      marks();
    },
    onSaved: () => {
      showRisks();
      showReload();
    },
    remount: () => {
      unmount();
      el.replaceChildren();
      mount(el, page ? page.params : params);
    },
  };

  const adv = stored();
  const panels = {};
  const nav = SECTIONS.map((s) => {
    const mark = h("span", { class: "badge warn", hidden: true, text: "unsaved" });
    const count = h("span", { class: "badge bad", hidden: true });
    const toggle = h("input", { type: "checkbox", checked: Boolean(adv[s.id]) });
    const toggleLabel = h("span");
    const advRow = h("label", { class: "adv-toggle", hidden: true }, toggle, toggleLabel);
    const node = h(
      "section",
      { class: "settings-panel", dataset: { section: s.id }, hidden: true },
      h("div", { class: "panel-head" }, h("div", {}, h("h2", { text: s.title }), h("p", { class: "muted", text: s.help })), advRow),
      h("div", { class: "stack" }, LAZY[s.id] ? [] : BUILD[s.id](ctx)),
    );
    let lazy;
    const load = () => LAZY[s.id] && (lazy ||= LAZY[s.id]().then((m) => mine === seq && node.lastChild.append(...m.cards(ctx)), (e) => toastError(e, (lazy = null))));
    const showAdv = (on) => {
      node.classList.toggle("show-adv", on);
      toggle.checked = on;
    };
    toggle.addEventListener("change", () => {
      showAdv(toggle.checked);
      const now = stored();
      now[s.id] = toggle.checked;
      try {
        localStorage.setItem(ADV_KEY, JSON.stringify(now));
      } catch {
        // private mode: the choice lasts until the page is left
      }
    });
    showAdv(Boolean(adv[s.id]));
    const link = h("a", { href: settingsHref(s.id) }, h("span", { text: s.title }), mark, count);
    panels[s.id] = { node, link, mark, count, advRow, toggleLabel, showAdv, load };
    return link;
  });

  // Marks per section: unsaved cards, and cards that failed plus warnings about its settings
  const marks = () => {
    for (const s of SECTIONS) {
      const p = panels[s.id];
      const cards = Object.entries(state).filter(([id]) => cardSection[id] === s.id);
      const problems = cards.filter(([, v]) => v.problem).length + risks.filter((r) => r.level !== "info" && sectionOfKey(r.keys[0] || "") === s.id).length;
      const dirty = cards.some(([, v]) => v.dirty);
      p.mark.hidden = !dirty;
      p.count.hidden = !problems;
      p.count.textContent = String(problems);
      p.count.title = `${problems} problem${problems === 1 ? "" : "s"}`;
      const n = p.node.querySelectorAll(".adv").length;
      p.advRow.hidden = !n;
      p.toggleLabel.textContent = `Show advanced (${n})`;
    }
    // A warning about an advanced field shows it
    for (const k of risks.flatMap((r) => r.keys)) {
      const f = document.getElementById(fieldId(k));
      if (f && f.closest(".adv")) panels[sectionOfKey(k)].showAdv(true);
    }
  };

  async function showRisks() {
    const a = await assistant(true);
    if (mine !== seq) return;
    risks = (a && a.risks) || [];
    riskBox.hidden = !risks.length;
    const nodes = riskList(risks);
    risks.forEach((r, i) => {
      if (r.keys[0]) nodes[i].append(" ", h("a", { href: settingsHref(sectionOfKey(r.keys[0]), r.keys[0]), text: "Show setting" }));
    });
    riskBox.replaceChildren(h("h2", { text: "Warnings" }), ...nodes);
    marks();
  }

  // A refused hand edit of the config file, and saved settings that wait for a restart
  async function showReload() {
    let status;
    try {
      status = await settingsStatus();
    } catch {
      return;
    }
    if (mine !== seq) return;
    const parts = noticeParts(status);
    reloadBox.hidden = !parts;
    if (!parts) return void reloadBox.replaceChildren();
    const lines = [];
    if (parts.error) {
      lines.push(
        h("p", {}, h("strong", { text: "The last edit to the config file was refused." }), " ", h("span", { text: "The settings from before it are still running. Fix the file and save it again." })),
        h("p", {}, h("code", { text: parts.error })),
      );
    }
    if (parts.pending.length) {
      const links = parts.pending.flatMap((key, i) => [i ? ", " : null, h("a", { href: settingsHref(sectionOfKey(key), key) }, h("code", { text: key }))]);
      lines.push(h("p", {}, h("strong", { text: "Restart to apply:" }), " ", ...links));
    }
    reloadBox.replaceChildren(...lines);
  }
  const poll = setInterval(showReload, POLL_MS);
  ctx.cleanup.push(() => clearInterval(poll));

  // Search the settings catalog (061), the same list the command palette uses
  const results = h("ul", { class: "search-results", hidden: true });
  const search = h("input", { class: "input", type: "search", placeholder: "Search settings", "aria-label": "Search settings", autocomplete: "off" });
  const find = (q) => rank(q, settingsCatalog(), entryText, 10);
  const go = (hit) => {
    clear();
    navigate(hit.href);
  };
  const clear = () => {
    search.value = "";
    results.hidden = true;
  };
  search.addEventListener("input", () => {
    const q = search.value.trim();
    if (q.length < 2) return void (results.hidden = true);
    const hits = find(q);
    results.replaceChildren(
      ...(hits.length
        ? hits.map((hit) => h("li", {}, h("button", { type: "button", class: "link", onclick: () => go(hit) }, h("span", { text: hit.label }), h("small", { class: "muted", text: ` · ${hit.detail}` }))))
        : [h("li", { class: "muted", text: "Nothing matched." })]),
    );
    results.hidden = false;
  });
  search.addEventListener("keydown", (ev) => {
    if (ev.key === "Escape") clear();
    if (ev.key === "Enter") {
      const hits = find(search.value.trim());
      if (hits.length) go(hits[0]);
    }
  });

  // Open a section, then wait up to 5 s for the field's card to load and jump to it
  const show = ({ path, query }) => {
    const field = query.get("field");
    // A card's address opens the section that holds the card (048: plugins moved out of
    // Integrations, and old links name that section)
    const card = field && fieldId(field).startsWith("card-") ? cardSection[fieldId(field).slice(5)] : null;
    const s = sectionOf(card || path[0] || (field && field.includes(".") ? sectionOfKey(field) : ""));
    for (const x of SECTIONS) {
      const p = panels[x.id];
      p.node.hidden = x.id !== s.id;
      if (x.id === s.id) p.link.setAttribute("aria-current", "page");
      else p.link.removeAttribute("aria-current");
    }
    panels[s.id].load();
    // The pills scroll sideways at phone width; keep the current one in view
    const link = panels[s.id].link;
    const nav = link.parentElement;
    nav.scrollLeft += link.getBoundingClientRect().left - nav.getBoundingClientRect().left - 16;
    clearTimeout(jumpTimer);
    if (!field) return;
    const id = fieldId(field);
    const fallback = `card-${field.split(".")[0] === "watch" ? "watcher" : field.split(".")[0]}`;
    const started = Date.now();
    const jump = () => {
      if (mine !== seq) return;
      const late = Date.now() - started > 5000;
      const target = document.getElementById(id) || (late ? document.getElementById(fallback) : null);
      if (!target) return void (late || (jumpTimer = setTimeout(jump, 100)));
      if (target.closest(".adv")) panels[s.id].showAdv(true);
      // A field on a tab that is not shown (048: plugin tabs): show its tab first
      const tab = target.closest("[role=tabpanel][hidden]");
      if (tab) document.getElementById(tab.getAttribute("aria-labelledby"))?.click();
      target.scrollIntoView({ block: "center" });
      if (target.matches("input, select, textarea")) target.focus({ preventScroll: true });
      const mark = target.closest("label.field") || target;
      mark.classList.add("flash");
      setTimeout(() => mark.classList.remove("flash"), 2000);
    };
    jump();
  };

  const leave = (ev) => {
    if (Object.values(state).some((v) => v.dirty)) {
      ev.preventDefault();
      ev.returnValue = "";
    }
  };
  window.addEventListener("beforeunload", leave);
  ctx.cleanup.push(() => window.removeEventListener("beforeunload", leave), () => clearTimeout(jumpTimer));

  el.append(
    h(
      "div",
      { class: "page-head" },
      h("div", {}, h("h1", { text: "Settings" }), h("p", { class: "muted", text: "Saved to the config file. Most settings apply at once; each save names any that wait for a restart." })),
      h("div", { class: "settings-search" }, search, results),
    ),
    reloadBox,
    riskBox,
    h("div", { class: "settings-layout" }, h("nav", { class: "settings-nav", "aria-label": "Settings sections" }, nav), h("div", {}, SECTIONS.map((s) => panels[s.id].node))),
  );
  // A ? beside each card heading opens its help (014)
  ctx.cleanup.push(attachHelp(el));
  page = { params, ctx, show };
  show(params);
  showRisks();
  showReload();
}

/** Another section or field of Settings: shown in place, so unsaved input stays */
export function update(params) {
  page.params = params;
  page.show(params);
}

export function unmount() {
  seq += 1;
  if (page) for (const f of page.ctx.cleanup) f();
  page = null;
}
