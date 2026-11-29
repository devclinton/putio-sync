// Library check page (feature 063): where Put.io, the download folder and Radarr/Sonarr
// disagree, a section per kind, each row with its one fix. The page shows the last
// comparison; only Refresh (or a doctor run) lists Put.io again.

import { get, post } from "../api.js";
import { confirm, docs, empty, h, refill, toast, toastError } from "../app.js";
import { bytes, dateTime, relative } from "../format.js";
import { fixable, reasonText, sections } from "../library.js";
import { selection } from "../select.js";

const CONFIRM_NAMES = 10;
const MAX_ITEMS = 200;

let els = null;
let busy = false;
let snapshot = null;
// One selection per kind, kept across renders
let sels = {};
// Kind → the section as last rendered
let shown = {};

export function mount(el) {
  busy = false;
  snapshot = null;
  sels = {};
  shown = {};
  els = {
    summary: h("p", { class: "muted", text: "Loading…" }),
    refresh: h("button", { type: "button", class: "btn btn-primary", onclick: refresh }, "Refresh"),
    body: h("div", { class: "stack library" }),
  };
  el.append(
    h("div", { class: "page-head" }, h("div", {}, h("h1", { text: "Library check" }), els.summary, h("p", { class: "small" }, docs("web-ui", "library-check", "About this page"))), h("div", { class: "toolbar" }, els.refresh)),
    els.body,
  );
  load();
}

export function unmount() {
  els = null;
  snapshot = null;
  sels = {};
}

// ---- Data -------------------------------------------------------------------

async function load() {
  try {
    const answer = await get("/library");
    if (els) render(answer.snapshot);
  } catch (e) {
    if (els) showError(e);
  }
}

function setBusy(on, text) {
  busy = on;
  if (!els) return;
  els.refresh.disabled = on;
  for (const b of els.body.querySelectorAll("button")) b.disabled = on;
  for (const s of Object.values(sels)) s.busy(on);
  if (on && text) els.summary.textContent = text;
}

async function refresh() {
  if (busy || !els) return;
  setBusy(true, "Listing Put.io and comparing… A large account takes a few minutes.");
  try {
    const answer = await post("/library/refresh");
    busy = false;
    if (els) render(answer.snapshot);
  } catch (e) {
    toastError(e);
    busy = false;
    if (els) snapshot ? render(snapshot) : showError(e);
  } finally {
    setBusy(false);
  }
}

function showError(e) {
  els.summary.textContent = "";
  els.body.replaceChildren(
    h(
      "section",
      { class: "card" },
      h("h2", { text: "Can't load the Library check" }),
      h("p", { class: "error-text", text: e.details ? `${e.error}: ${e.details}` : e.error }),
      h("button", { type: "button", class: "btn spaced", onclick: load }, "Retry"),
    ),
  );
}

// ---- Fixes ------------------------------------------------------------------

async function apply(section, keys) {
  if (busy || !els) return;
  const items = fixable(section, keys, MAX_ITEMS);
  if (!items.length) return;
  if (section.danger) {
    const names = items.slice(0, CONFIRM_NAMES).map((k) => section.rows.find((r) => r.key === k).name);
    const more = items.length - names.length;
    const ok = await confirm({
      title: items.length === 1 ? "Delete this file from Put.io?" : `Delete ${items.length} files from Put.io?`,
      text: `The local copies stay, and this can't be undone: ${more > 0 ? `${names.join(", ")}, and ${more} more` : names.join(", ")}`,
      verb: "Delete from Put.io",
    });
    if (!ok) return;
  }
  setBusy(true);
  try {
    const outcome = await post("/library/fix", { fix: section.fix, items, confirm: Boolean(section.danger) });
    const first = outcome.failed[0] || outcome.skipped[0];
    toast(`${section.verb}: ${outcome.done.length} done, ${outcome.skipped.length} skipped, ${outcome.failed.length} failed`, outcome.failed.length ? "error" : "ok", first ? first.reason : null);
    busy = false;
    if (els) render(outcome.snapshot);
  } catch (e) {
    toastError(e);
  } finally {
    setBusy(false);
  }
}

// ---- Rendering --------------------------------------------------------------

function render(next) {
  snapshot = next;
  if (!snapshot) {
    els.summary.textContent = "Not compared yet.";
    els.body.replaceChildren(
      h(
        "section",
        { class: "card" },
        empty("No comparison yet", "Refresh lists your Put.io files once and compares them with the download folder and the history. Nothing is changed."),
        h("button", { type: "button", class: "btn btn-primary spaced", onclick: refresh }, "Compare now"),
      ),
    );
    return;
  }
  const s = snapshot;
  els.summary.replaceChildren(
    "Compared ",
    h("time", { datetime: s.taken_at, title: dateTime(s.taken_at), text: relative(s.taken_at) }),
    ` · ${s.files} files on Put.io · ${s.in_sync} in sync · ${s.in_progress} in progress · ${s.excluded} left out by rules`,
  );
  const list = sections(s);
  const keep = {};
  shown = {};
  refill(
    els.body,
    s.complete ? null : h("p", { class: "warn-text", text: "Put.io could not be listed in full, so files gone from Put.io are not shown. Refresh to try again." }),
    s.truncated ? h("p", { class: "muted", text: "Only the first 500 of each kind are shown. Fix some and refresh to see the rest." }) : null,
    list.length ? list.map((section) => card(section, keep)) : h("section", { class: "card" }, empty("Everything agrees", "Put.io, the download folder and Radarr/Sonarr hold the same files.")),
  );
  sels = keep;
  for (const sel of Object.values(sels)) sel.update();
}

function card(section, keep) {
  const kind = section.kind;
  let sel = null;
  if (section.fix) {
    // The bar's button acts on the section as last rendered
    sel = sels[kind] || selection({ actions: [h("button", { type: "button", class: `btn btn-small${section.danger ? " btn-danger" : ""}`, onclick: () => apply(shown[kind], sels[kind].ids) }, section.verb)] });
    keep[kind] = sel;
    sel.reset(section.rows.filter((r) => r.fix === section.fix).map((r) => r.key));
  }
  shown[kind] = section;
  const hidden = section.total - section.rows.length;
  return h(
    "section",
    { class: "card wide" },
    h("h2", {}, section.title, " ", h("span", { class: "badge", text: String(section.total) })),
    h("p", { class: "muted", text: section.about }),
    sel ? sel.bar : null,
    h(
      "table",
      { class: "table" },
      h(
        "thead",
        {},
        h("tr", {}, sel ? h("th", { class: "select-cell" }, h("span", { class: "visually-hidden", text: "Select" })) : null, h("th", { text: "Name" }), h("th", { class: "right", text: "Size" }), h("th", { text: "Why" }), h("th", { class: "right", text: "Fix" })),
      ),
      h("tbody", {}, section.rows.map((r) => row(section, sel, r))),
    ),
    hidden > 0 ? h("p", { class: "muted", text: `and ${hidden} more` }) : null,
  );
}

function row(section, sel, r) {
  let why = reasonText(r);
  if (r.kind === "arr_waiting" && r.since) {
    const at = new Date(r.since * 1000).toISOString();
    why = h("span", {}, "Finished ", h("time", { datetime: at, title: dateTime(at), text: relative(at) }));
  }
  let fix = null;
  if (r.fix === "open_arr" && r.url) fix = h("a", { class: "btn btn-small", href: r.url, target: "_blank", rel: "noopener" }, `Open ${r.app}`);
  else if (section.fix && r.fix === section.fix) fix = h("button", { type: "button", class: `btn btn-small${section.danger ? " btn-danger" : ""}`, "aria-label": `${section.verb}: ${r.name}`, disabled: busy, onclick: () => apply(section, [r.key]) }, section.verb);
  else if (r.kind === "arr_waiting") fix = h("span", { class: "muted", text: "Open it in Radarr or Sonarr" });
  return h(
    "tr",
    {},
    sel ? sel.box(r.key, { label: `Select ${r.name}` }) : null,
    h("td", { class: "name-cell name", "data-label": "Name" }, h("span", { text: r.name }), h("small", { class: "muted block", text: r.path })),
    h("td", { class: "num right nowrap", "data-label": "Size", text: r.size > 0 ? bytes(r.size) : "—" }),
    h("td", { "data-label": "Why" }, why || "—"),
    h("td", { class: "actions-cell", "data-label": "Fix" }, h("div", { class: "row-actions" }, fix)),
  );
}
