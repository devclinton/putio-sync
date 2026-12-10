// Shell: hash router, auth gate, polling, toasts and confirmations.
// Pages export { mount(el, params), unmount() } and import helpers from here,
// api.js and format.js; they never import each other.

import { authStatus, get, getIdentity, getToken, logout, onAuthExpired, post } from "./api.js";
import { choice, setConfigured, setLanguage, tr } from "./i18n.js";
import { who } from "./signin.js";
import { due, readSeen, store } from "./tour.js";
import * as status from "./pages/status.js";
import * as active from "./pages/active.js";
import * as queue from "./pages/queue.js";
import * as putio from "./pages/putio.js";
import * as files from "./pages/files.js";
import * as transfers from "./pages/transfers.js";
import * as history from "./pages/history.js";
import * as login from "./pages/login.js";
import * as news from "./pages/news.js";

const PAGES = { status, active, queue, putio, files, transfers, history, login, news };
// Pages most visits never open load on first use, so they don't weigh on the first load
const LAZY = {
  stats: () => import("./pages/stats.js"),
  doctor: () => import("./pages/doctor.js"),
  library: () => import("./pages/library.js"),
  logs: () => import("./pages/logs.js"),
  search: () => import("./pages/search.js"),
  settings: () => import("./pages/settings.js"),
  setup: () => import("./pages/setup.js"),
};
// Asset path of each LAZY page, for the load-error report (a rejected import() fires no window event)
const lazyFile = (name) => `pages/${name}.js`;
const loadFailed = (file, e) => globalThis.putioReportLoad?.(file, e);
const loaded = {};
const page = (name) => PAGES[name] || loaded[name];
const known = (name) => Boolean(PAGES[name] || LAZY[name]);
const TITLES = {
  status: "Status",
  active: "Active",
  queue: "Queue",
  putio: "Put.io",
  files: "Local files",
  transfers: "Transfers",
  history: "History",
  search: "Release search",
  stats: "Stats",
  doctor: "Doctor",
  library: "Library check",
  logs: "Logs",
  settings: "Settings",
  login: "Sign in",
  setup: "Set up",
  news: "What's new",
};
const PAGE_KEY = "putio-sync.page";
const BACKOFF_MS = 10000;
const TOAST_MS = 6000;

const view = document.getElementById("view");
// The skip link focuses the page without touching the hash, which the router reads as a route
document.querySelector("a.skip")?.addEventListener("click", (event) => {
  event.preventDefault();
  view.focus();
});
const banner = document.getElementById("banner");

let current = null;
let currentName = "status";
let polls = new Set();
let loginParams = {};
// Set at boot when the daemon waits for its first-run setup (feature 013)
let setupMode = false;
// What's new (feature 017) is checked once per page load, on the first signed-in page;
// a failed check (an expired token, say) is tried again on the next one
let newsChecked = false;
// The crash notice (feature 058) is checked once per page load the same way
let crashChecked = false;
// ...and so is the question about usage and error reports (feature 072), after the crash check
let consentChecked = false;

// DOM helper

/**
 * Build an element. `attrs` keys: `class`, `text`, `on<event>` handlers, `dataset`,
 * boolean or string attributes. Children are nodes, strings or arrays; null is skipped.
 * Text always goes through text nodes, never HTML.
 */
export function h(tag, attrs = {}, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs || {})) {
    if (value == null || value === false) continue;
    if (key === "class") el.className = value;
    else if (key === "text") el.textContent = value;
    else if (key === "dataset") Object.assign(el.dataset, value);
    else if (key.startsWith("on")) el.addEventListener(key.slice(2), value);
    else if (key === "style") el.style.cssText = value; // CSSOM, so a strict CSP allows it
    else el.setAttribute(key, value === true ? "" : value);
  }
  append(el, children);
  return el;
}

/** A link to the docs book's `page`, at heading `id` (055) */
export const docs = (page, id, text = "Docs") =>
  h("a", { href: `https://devclinton.github.io/putio-sync/docs/${page}.html${id ? "#" + id : ""}`, target: "_blank", rel: "noopener", onclick: () => globalThis.putioReport?.({ type: "feature", name: "guide_open" }) }, text);

/**
 * A row's reason line (066) from ui/waiting.js: the words, a link to the setting or page
 * behind them, and the guide for an error. Null for no line.
 */
export function reasonLine(line) {
  if (!line) return null;
  const tone = { warn: "warn-text", error: "error-text" }[line.tone] || "muted";
  return h(
    "small",
    { class: `${tone} block reason-line` },
    h("span", { text: line.text }),
    line.link ? [" ", h("a", { href: line.link.href }, line.link.label)] : null,
    line.guide ? [" ", docs(line.guide.slug, "", `Guide: ${line.guide.title}`)] : null,
  );
}

// Replace an element's children like `h` adds them: null and false are skipped and
// arrays are flattened. The DOM's own `replaceChildren` shows null as the text "null".
export function fill(el, ...children) {
  el.replaceChildren();
  append(el, children);
}

// Polled pages rebuild their DOM; `refill` is `fill` that keeps what the user was doing:
// keyboard focus stays on the same control and `<details>` that were open stay open.
// Controls are matched by `data-key`, id, aria-label or text, then by order among equals.
const CONTROLS = "button, a[href], input, select, textarea, summary, [tabindex]";

function keyed(root, selector, name) {
  const seen = new Map();
  return [...root.querySelectorAll(selector)].map((el) => {
    const base = name(el);
    const n = seen.get(base) || 0;
    seen.set(base, n + 1);
    return [`${base}#${n}`, el];
  });
}

const controlName = (el) => el.dataset.key || el.id || el.getAttribute("aria-label") || `${el.tagName}:${(el.textContent || "").trim().slice(0, 60)}`;
const detailsName = (el) => (el.querySelector("summary") ? el.querySelector("summary").textContent : "");

export function refill(el, ...children) {
  const active = document.activeElement;
  const focused = active && el.contains(active) ? keyed(el, CONTROLS, controlName).find(([, c]) => c === active) : null;
  const open = new Set(keyed(el, "details[open]", detailsName).map(([k]) => k));
  fill(el, ...children);
  if (open.size) for (const [k, d] of keyed(el, "details", detailsName)) if (open.has(k)) d.open = true;
  if (focused) {
    const again = keyed(el, CONTROLS, controlName).find(([k]) => k === focused[0]);
    if (again && !again[1].disabled) again[1].focus({ preventScroll: true });
  }
}

function append(el, children) {
  for (const child of children) {
    if (child == null || child === false) continue;
    if (Array.isArray(child)) append(el, child);
    else el.append(child instanceof Node ? child : String(child));
  }
}

// Storage

function remember(hash) {
  try {
    window.localStorage.setItem(PAGE_KEY, hash);
  } catch {
    // storage unavailable
  }
}

function remembered() {
  try {
    return window.localStorage.getItem(PAGE_KEY);
  } catch {
    return null;
  }
}

// Router

/** "#/stats/x?range=30d" → { name: "stats", path: ["x"], query: URLSearchParams } */
function parse(hash) {
  const [route, search = ""] = hash.replace(/^#\/?/, "").split("?", 2);
  const parts = route.split("/").filter(Boolean);
  const name = known(parts[0]) ? parts[0] : "status";
  return { name, path: known(parts[0]) ? parts.slice(1) : [], query: new URLSearchParams(search) };
}

/** Go to `hash` (e.g. "#/queue"); re-renders when it is already the current route. */
export function navigate(hash) {
  if (window.location.hash === hash) {
    focusNext = true;
    route();
  }
  else window.location.hash = hash;
}

// Set when the person changed page (not on first load or a poll), so the new page gets the focus
let focusNext = false;

function route() {
  if (setupMode) {
    if (currentName !== "setup" || !current) mount("setup", {});
    return;
  }
  const { name, path, query } = parse(window.location.hash);
  if (name !== "login" && !getToken() && !getIdentity()) {
    showLogin({});
    return;
  }
  if (name === "login") {
    const params = loginParams;
    loginParams = {};
    mount("login", { ...params, query, back: remembered() });
    return;
  }
  remember(window.location.hash || "#/status");
  // A page with `update` shows another address of itself in place (Settings sections, 046)
  if (current && current === page(name) && current.update) {
    focusNext = false;
    return void current.update({ path, query });
  }
  const shown = mount(name, { path, query });
  // Reported for the pages the daemon counts (the sign-in and setup pages are not among them)
  if (name !== "login" && name !== "setup") Promise.resolve(shown).then((ok) => ok !== false && globalThis.putioReport?.({ type: "page", name }));
  if (!crashChecked) {
    crashChecked = true;
    import("./crash.js").then((m) => m.checkCrash()).then((ok) => (crashChecked = ok), (e) => ((crashChecked = false), loadFailed("crash.js", e)));
  }
  if (!consentChecked) {
    consentChecked = true;
    import("./consent.js").then((m) => m.checkConsent()).then((ok) => (consentChecked = ok), (e) => ((consentChecked = false), loadFailed("consent.js", e)));
  }
  if (!newsChecked) {
    newsChecked = true;
    news.checkNews().then((ok) => {
      newsChecked = ok;
      if (ok) news.checkUpdate();
    });
  }
}

let mountSeq = 0;

/** Show page `name`, loading it first when it is one of the LAZY pages */
function mount(name, params) {
  const seq = ++mountSeq;
  const mod = page(name);
  if (mod) return show(name, mod, params);
  return LAZY[name]().then(
    (m) => {
      loaded[name] = m;
      if (seq === mountSeq) show(name, m, params);
      return true;
    },
    (e) => {
      loadFailed(lazyFile(name), e);
      if (seq === mountSeq) toast("Couldn't load this page. Reload to try again.", "error", String(e));
      return false;
    },
  );
}

function show(name, mod, params) {
  if (current) {
    try {
      current.unmount();
    } catch (e) {
      console.error(e);
    }
  }
  for (const p of polls) p.stop();
  polls = new Set();
  setBanner(false);
  // 068: the Release search link shows once a search server is set; asked on the first
  // signed-in page, and again after Settings, where it is set
  if (name !== "login" && name !== "setup" && (searchLink === null || currentName === "settings")) showSearchLink();

  document.body.classList.toggle("signed-out", name === "login" || name === "setup");
  for (const a of document.querySelectorAll("#nav a")) {
    if (a.dataset.page === name) a.setAttribute("aria-current", "page");
    else a.removeAttribute("aria-current");
  }
  moreButton.classList.toggle("current", Boolean(document.querySelector('#nav a[data-more][aria-current="page"]')));
  currentName = name;
  showTitle();
  // Signed in by Tailscale only: there is nothing to sign out of here
  const id = getIdentity();
  document.getElementById("signout").hidden = name === "login" || name === "setup" || (!getToken() && Boolean(id) && !id.session);
  showWho();

  view.replaceChildren();
  enter();
  current = mod;
  current.mount(view, params);
  closeMore();
  // Keyboard and screen-reader users land on the new page, not on the link they used
  if (focusNext) view.focus({ preventScroll: true });
  focusNext = false;
  startTour(name);
}

// null until asked; then whether release search is set up (068)
let searchLink = null;
function showSearchLink() {
  searchLink = false;
  get("/search/status").then(
    (status) => {
      searchLink = Boolean(status && status.enabled);
      document.querySelector('#nav a[data-page="search"]').hidden = !searchLink;
    },
    () => (searchLink = null),
  );
}

// Phones: the bar shows four pages and a More button that opens the rest
const nav = document.getElementById("nav");
const moreButton = document.getElementById("more");
function closeMore(restoreFocus) {
  nav.classList.remove("more-open");
  moreButton.setAttribute("aria-expanded", "false");
  if (restoreFocus) moreButton.focus();
}
moreButton.addEventListener("click", () => {
  const open = !nav.classList.contains("more-open");
  nav.classList.toggle("more-open", open);
  moreButton.setAttribute("aria-expanded", String(open));
  if (open) nav.querySelector("a[data-more]").focus();
});
nav.addEventListener("click", (ev) => ev.target.closest("a") && closeMore());
nav.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape" && nav.classList.contains("more-open")) closeMore(true);
});
document.addEventListener("click", (ev) => {
  if (nav.classList.contains("more-open") && !nav.contains(ev.target)) closeMore();
});

// Page tours (feature 014): a page's short tour, the first time it opens in this browser.
// Never on the sign-in or setup pages; the card and its words load only when one is due.
let tourUi = null;
function startTour(name) {
  if (tourUi) tourUi.then((m) => m.stop(), () => {});
  if (!due(name, readSeen(store()), { setup: setupMode })) return;
  tourUi ||= import("./tour_ui.js");
  tourUi.then((m) => currentName === name && m.start(name), () => (tourUi = null));
}

function showTitle() {
  document.title = `${tr(TITLES[currentName])} · putio-sync`;
}
document.addEventListener("languagechange", showTitle);

// One entrance per page change; app.css only animates it without reduced motion.
let enterTimer = null;
function enter() {
  clearTimeout(enterTimer);
  view.classList.add("enter");
  enterTimer = setTimeout(() => view.classList.remove("enter"), 500);
}

/** Show the sign-in page; `params` may carry `reason` and `retryAfter`. */
/** "login (Tailscale)" or "login (GitHub)" in the top bar when no token is in use */
function showWho() {
  const el = document.getElementById("who");
  const id = getIdentity();
  el.hidden = !id || Boolean(getToken());
  Object.assign(el, who(getToken() ? null : id));
}

function showLogin(params) {
  loginParams = params;
  if (window.location.hash === "#/login") route();
  else window.location.hash = "#/login";
}

/** Where to go after signing in: the last page visited, else the status page. */
export function afterLogin() {
  const last = remembered();
  navigate(last && !last.startsWith("#/login") ? last : "#/status");
}

/**
 * An empty state: what would be here, and how it gets filled. Use it in place of
 * an empty table or list.
 */
export function empty(title, hint = null) {
  return h("div", { class: "empty" }, h("strong", { text: title }), hint ? h("p", { text: hint }) : null);
}

// Appearance

const MODE_LABELS = { system: "System", light: "Light", dark: "Dark" };
const modeButton = document.getElementById("mode");

function showMode() {
  const label = MODE_LABELS[window.appearance.get().mode];
  modeButton.firstElementChild.textContent = label;
  modeButton.setAttribute("aria-label", `Appearance: ${label}`);
}

let themingTimer = null;
document.addEventListener("appearancechange", () => {
  showMode();
  // Fade colours across the page for this change only
  clearTimeout(themingTimer);
  document.documentElement.classList.add("theming");
  themingTimer = setTimeout(() => document.documentElement.classList.remove("theming"), 350);
});

modeButton.addEventListener("click", () => {
  const modes = window.appearance.MODES;
  const next = modes[(modes.indexOf(window.appearance.get().mode) + 1) % modes.length];
  window.appearance.set({ mode: next });
});
showMode();

// Polling

function setBanner(shown) {
  banner.hidden = !shown;
}

/**
 * Call `fn` now and every `ms` until the page unmounts. Pauses while the tab is hidden.
 * A network error (status 0) shows the disconnected banner and slows to 10 s until the
 * next success. Returns { now(), stop() }; `now()` runs it at once (after an action).
 */
export function poll(fn, ms) {
  const p = { timer: null, running: false, stopped: false };
  p.tick = async () => {
    clearTimeout(p.timer);
    p.timer = null;
    if (p.stopped || p.running || document.hidden) return;
    p.running = true;
    let delay = ms;
    try {
      await fn();
      setBanner(false);
    } catch (e) {
      if (e && e.network) {
        setBanner(true);
        delay = BACKOFF_MS;
      } else if (e && (e.status === 401 || e.status === 429)) {
        p.stopped = true;
      } else {
        console.error(e);
      }
    }
    p.running = false;
    if (!p.stopped && !document.hidden) p.timer = setTimeout(p.tick, delay);
  };
  p.now = () => p.tick();
  p.stop = () => {
    p.stopped = true;
    clearTimeout(p.timer);
    polls.delete(p);
  };
  polls.add(p);
  p.tick();
  return { now: p.now, stop: p.stop };
}

document.addEventListener("visibilitychange", () => {
  if (document.hidden) return;
  for (const p of polls) if (!p.timer) p.tick();
});

// Toasts and confirmations

/**
 * Show a short message. `kind` is "ok" (gone after 6 s) or "error" (stays until
 * dismissed). `detail` is an optional second line.
 */
/** Copy `text`; falls back to a hidden textarea where the Clipboard API is missing
 * (it needs HTTPS, and the NAS serves plain HTTP) or refused. */
export async function copyText(text) {
  if (navigator.clipboard && window.isSecureContext) {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // Permission refused: try the hidden textarea
    }
  }
  const area = h("textarea", { readonly: true, style: "position:fixed;top:0;left:0;opacity:0" });
  area.value = text;
  document.body.append(area);
  area.select();
  const ok = document.execCommand("copy");
  area.remove();
  if (!ok) throw new Error("copy refused");
}

export function toast(text, kind = "ok", detail = null) {
  const close = h("button", { type: "button", "aria-label": "Dismiss", text: "×" });
  const el = h(
    "div",
    { class: `toast ${kind}`, role: kind === "error" ? "alert" : "status" },
    h("p", {}, text, detail ? h("small", { text: detail }) : null),
    close,
  );
  close.addEventListener("click", () => el.remove());
  document.getElementById("toasts").append(el);
  if (kind !== "error") setTimeout(() => el.remove(), TOAST_MS);
}

/**
 * Turn the Pause local downloads switch on or off (feature 039) and say so. Resolves true
 * when the switch changed; an error is toasted and resolves false.
 */
export async function setNasPaused(on) {
  try {
    await post(`/local/queue/${on ? "pause" : "resume"}`);
    toast(on ? "Local downloads paused" : "Local downloads resumed");
    return true;
  } catch (e) {
    if (e.status !== 401 && e.status !== 429) toast(`Couldn't ${on ? "pause" : "resume"} local downloads`, "error", e.details ? `${e.error}: ${e.details}` : e.error);
    return false;
  }
}

/**
 * The banner shown while the Pause local downloads switch is on, with a Resume button.
 * `update(paused)` shows or hides it; `onChange` runs after the switch is turned off here.
 */
export function nasBanner(onChange = () => {}) {
  const button = h("button", { type: "button", class: "btn btn-small", onclick: resume }, "Resume");
  const el = h("div", { class: "notice nas-paused", role: "status", hidden: true }, h("strong", { text: "Local downloads paused" }), h("span", { text: " Nothing new starts downloading here; Put.io keeps downloading." }), button);
  async function resume() {
    button.disabled = true;
    const done = await setNasPaused(false);
    if (button.isConnected) button.disabled = false;
    if (done) onChange();
  }
  return {
    el,
    update(paused) {
      el.hidden = !paused;
    },
  };
}

/**
 * The notice shown while new downloads wait for free space (`[download] min_free_space_mb`).
 * `update(lowDisk)` takes the status page's `low_disk` (or null) and shows or hides it.
 */
export function lowDiskBanner() {
  const free = h("span", { class: "muted" });
  const el = h("div", { class: "notice low-disk", role: "status", hidden: true }, h("strong", { text: "Low disk space" }), h("span", { text: " New downloads wait until there is more free space; running ones continue." }), free);
  return {
    el,
    update(lowDisk, bytes) {
      el.hidden = !lowDisk;
      if (lowDisk) free.textContent = ` ${bytes(lowDisk.free_bytes)} free, minimum ${bytes(lowDisk.min_free_bytes)}.`;
    },
  };
}

/** Toast an API error with its `error` and `details`. */
export function toastError(err) {
  toast(err && err.error ? err.error : String(err), "error", err && err.details);
}

/**
 * Ask before a destructive action. Resolves true when `verb` is chosen.
 * The dismiss button ("Cancel" unless `dismiss` says otherwise) has the focus, so Enter or Escape keeps things as they are.
 */
export function confirm({ title, text, verb, dismiss }) {
  const dialog = document.getElementById("confirm");
  document.getElementById("confirm-title").textContent = title;
  document.getElementById("confirm-text").textContent = text || "";
  document.getElementById("confirm-ok").textContent = verb || "Confirm";
  document.getElementById("confirm-cancel").textContent = dismiss || "Cancel";
  dialog.returnValue = "cancel";
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => resolve(dialog.returnValue === "ok"), {
      once: true,
    });
    dialog.showModal();
    document.getElementById("confirm-cancel").focus();
  });
}

// Boot

onAuthExpired(async (err) => {
  // A Tailscale identity that was let in may have been taken off the allow-list
  if (!getToken() && getIdentity()) await authStatus().catch(() => {});
  if (err.status === 429) {
    showLogin({ reason: "Too many attempts.", retryAfter: err.retryAfter });
  } else {
    showLogin({ reason: "Your session has expired. Sign in again." });
  }
});

/** No palette on the sign-in, setup and sign-in pages, or over another dialog */
export function paletteBlocked() {
  if (document.body.classList.contains("signed-out")) return true;
  if (/^#\/(login|setup|signin)\b/.test(window.location.hash)) return true;
  return Boolean(document.querySelector("dialog[open]:not(#palette)"));
}

document.getElementById("signout").addEventListener("click", async () => {
  await logout();
  showLogin({ reason: "Signed out." });
});

window.addEventListener("hashchange", () => (focusNext = true));
window.addEventListener("hashchange", route);
// The command palette (061) loads on first use; leaving a page by the back button closes it
const MAC = /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
let palette = null;
const loadPalette = () => (palette ||= import("./palette.js").catch((e) => (loadFailed("palette.js", e), Promise.reject(e, (palette = null)))));
const openPalette = () => loadPalette().then((m) => m.open(), toastError);
window.addEventListener("hashchange", () => palette && palette.then((m) => m.close(), () => {}));
document.addEventListener("keydown", (ev) => {
  if (ev.key.toLowerCase() !== "k" || ev.altKey || ev.shiftKey || (MAC ? !ev.metaKey || ev.ctrlKey : !ev.ctrlKey || ev.metaKey)) return;
  if (paletteBlocked()) return;
  ev.preventDefault();
  openPalette();
});
const find = document.getElementById("find");
find.addEventListener("click", openPalette);
find.setAttribute("aria-keyshortcuts", MAC ? "Meta+K" : "Control+K");
find.querySelector("kbd").textContent = MAC ? "⌘K" : "Ctrl+K";

// The saved language (feature 051), else the config's (060), else the browser's, before the
// first page shows. The sign-in page can't read settings and skips the call.
if (!choice() && getToken()) {
  try {
    setConfigured((await get("/settings/ui")).language);
  } catch {
    // the browser's languages decide
  }
}
await setLanguage(choice(), false);

// A daemon without a usable config serves the setup wizard instead
try {
  setupMode = (await authStatus()).setup_required === true;
} catch {
  // unreachable: route as usual and let the pages report it
}

if (setupMode) {
  route();
} else if (!window.location.hash || window.location.hash === "#" || window.location.hash === "#/") {
  const last = remembered();
  window.location.replace(last && (getToken() || getIdentity()) ? last : "#/status");
} else {
  route();
}
