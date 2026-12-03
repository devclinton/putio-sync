// Release search page (feature 068): a search box that asks the user's own Prowlarr or
// Jackett, a table of results (size, seeders, age, indexer and the 042 release check) and
// an Add button per result. The check is asked per result, on demand: for a link result it
// fetches the .torrent, which the indexer counts as a download. Links never reach the
// browser; a result is added by its id.

import { get, post } from "../api.js";
import { confirm, docs, empty, h, toast } from "../app.js";
import { bytes, relative } from "../format.js";
import { has, loadProvider } from "../provider.js";
import { MAX_QUERY, addHint, folderChoices, notAddable, pick, publishedIso, searchPath, swarm, verdict } from "../search.js";

let els = null;
let seq = 0;
let provider = null;
// Result id → the check answer, for the results on screen
let checks = new Map();
// Result ids that were added, so their button says so
let added = new Set();
let results = [];

const reason = (e) => (e && e.details ? `${e.error}: ${e.details}` : (e && e.error) || String(e));
const quiet = (e) => e && (e.status === 401);

export function mount(el, { query } = {}) {
  const mine = ++seq;
  checks = new Map();
  added = new Set();
  results = [];
  els = {
    q: h("input", { type: "search", class: "input grow", id: "search-q", name: "q", maxlength: String(MAX_QUERY), placeholder: "Release name", "aria-label": "Release name", autocomplete: "off", spellcheck: "false", enterkeyhint: "search" }),
    go: h("button", { type: "submit", class: "btn btn-primary" }, "Search"),
    folder: h("select", { class: "input", id: "search-folder" }, h("option", { value: "0", text: "Default folder" })),
    folderField: null,
    server: h("p", { class: "muted small" }),
    status: h("p", { class: "muted", role: "status", "aria-live": "polite" }),
    list: h("section", { class: "card wide", "aria-busy": "false" }),
    body: h("div", { class: "stack" }),
  };
  els.folderField = h("label", { class: "field search-folder", for: "search-folder", hidden: true }, h("span", { text: "Save into" }), els.folder);
  el.append(h("div", { class: "page-head" }, h("div", {}, h("h1", { text: "Release search" }), els.server)), els.body);
  els.body.append(h("p", { class: "muted", text: "Loading…" }));
  const first = query && query.get("q");
  get("/search/status").then(
    (status) => {
      if (mine !== seq || !els) return;
      if (!status.enabled) return void showOff();
      showForm(status, first);
    },
    (e) => {
      if (mine !== seq || !els || quiet(e)) return;
      els.body.replaceChildren(h("section", { class: "card" }, h("h2", { text: "Can't reach release search" }), h("p", { class: "error-text", text: reason(e) })));
    },
  );
}

export function unmount() {
  els = null;
  seq += 1;
}

function showOff() {
  els.body.replaceChildren(
    h(
      "section",
      { class: "card" },
      empty("Release search is not set up", "Point putio-sync at your own Prowlarr or Jackett to search for releases here."),
      h("p", { class: "toolbar search-off" }, h("a", { class: "btn btn-primary", href: "#/settings/integrations?field=card-search" }, "Open settings"), " ", docs("release-search", "", "How it works")),
    ),
  );
}

function showForm(status, first) {
  els.server.textContent = `Asks ${status.label} at ${status.server}`;
  els.list.replaceChildren(empty("Nothing searched yet", "Results come from the indexers of your own search server. Nothing is added until you press Add."));
  els.body.replaceChildren(
    h(
      "form",
      { class: "card add-form", role: "search", onsubmit: onSearch },
      h("div", { class: "toolbar" }, els.q, els.go),
      els.folderField,
      els.status,
    ),
    els.list,
  );
  // 069: a folder choice only where the provider can save into a folder
  const mounted = els;
  loadProvider().then(async (p) => {
    if (els !== mounted) return;
    provider = p;
    if (!has(p, "save_into_folder") || !has(p, "folders")) return;
    try {
      const listing = await get("/putio/files?parent_id=0");
      if (els !== mounted) return;
      // A found release goes to the default provider, so only its folders are offered
      // (with several providers the top level lists each one's, every row naming its own)
      const own = (listing.items || []).filter((f) => !f.provider || f.provider === p.name);
      els.folder.replaceChildren(...folderChoices(own).map((c) => h("option", { value: c.value, text: c.label })));
      els.folderField.hidden = false;
    } catch {
      // The default folder still works
    }
  });
  if (first) {
    els.q.value = first.slice(0, MAX_QUERY);
    run();
  } else els.q.focus({ preventScroll: true });
}

function onSearch(ev) {
  ev.preventDefault();
  run();
}

async function run() {
  const path = searchPath(els.q.value);
  if (!path) return void els.q.focus();
  globalThis.putioReport?.({ type: "feature", name: "release_search" });
  const mine = ++seq;
  els.go.disabled = true;
  els.list.setAttribute("aria-busy", "true");
  els.status.className = "muted";
  els.status.textContent = "Searching…";
  try {
    const answer = await get(path);
    if (mine !== seq || !els) return;
    results = answer.results || [];
    checks = new Map();
    added = new Set();
    // "Results" is a catalog string; a counted sentence would need a plural per language
    els.status.replaceChildren(h("span", { text: "Results" }), `: ${results.length}`);
    render();
  } catch (e) {
    if (mine !== seq || !els) return;
    els.status.textContent = "";
    if (!quiet(e)) {
      els.list.replaceChildren(h("h2", { text: "The search failed" }), h("p", { class: "error-text", role: "alert", text: e.status === 429 ? "Too many searches. Wait a minute and try again." : reason(e) }));
    }
  } finally {
    if (els) {
      els.go.disabled = false;
      els.list.setAttribute("aria-busy", "false");
    }
  }
}

function render() {
  if (!results.length) {
    return void els.list.replaceChildren(empty("No results", "Your search server found nothing for this. Try fewer words."));
  }
  els.list.replaceChildren(
    h(
      "table",
      { class: "table search-table" },
      h("caption", { class: "visually-hidden", text: "Search results" }),
      h("thead", {}, h("tr", {}, h("th", { scope: "col", text: "Release" }), h("th", { scope: "col", class: "right", text: "Size" }), h("th", { scope: "col", class: "right", text: "Seeders / peers" }), h("th", { scope: "col", text: "Age" }), h("th", { scope: "col", text: "Indexer" }), h("th", { scope: "col", text: "Release check" }), h("th", { scope: "col" }, h("span", { class: "visually-hidden", text: "Actions" })))),
      h("tbody", {}, results.map(row)),
    ),
  );
}

function row(r) {
  const why = notAddable(r.via);
  const check = verdict(checks.get(r.id));
  const done = added.has(r.id);
  const checkCell = check
    ? h("span", { class: `badge ${check.tone}`, title: check.title, text: check.text })
    : why
      ? h("span", { class: "muted", text: "—" })
      : h("button", { type: "button", class: "btn btn-small", "data-key": `check-${r.id}`, "aria-label": `Check ${r.title}`, onclick: (ev) => onCheck(ev.currentTarget, r) }, "Check");
  const reasonText = check && checks.get(r.id).verdict === "rejected" ? check.title : null;
  return h(
    "tr",
    {},
    h("td", { class: "name-cell", "data-label": "Release" }, h("bdi", { text: r.title }), why ? h("small", { class: "muted block", text: why }) : null, reasonText ? h("small", { class: "warn-text block", text: reasonText }) : null, check && check.note ? h("small", { class: "muted block", text: check.note }) : null),
    h("td", { class: "right nowrap", "data-label": "Size" }, r.size == null ? "—" : bytes(r.size)),
    h("td", { class: "right nowrap", "data-label": "Seeders / peers" }, swarm(r.seeders, r.leechers)),
    h("td", { class: "nowrap", "data-label": "Age" }, relative(publishedIso(r.published))),
    h("td", { "data-label": "Indexer" }, h("bdi", { text: r.indexer || "—" })),
    h("td", { "data-label": "Release check" }, checkCell),
    h(
      "td",
      { class: "actions-cell" },
      why
        ? null
        : h("button", { type: "button", class: "btn btn-small btn-primary", "data-key": `add-${r.id}`, disabled: done, title: addHint(r.via, has(provider, "torrent_file")), "aria-label": done ? `Added ${r.title}` : `Add ${r.title}`, onclick: (ev) => onAdd(ev.currentTarget, r) }, done ? "Added" : "Add"),
    ),
  );
}

async function onCheck(button, r) {
  const mounted = els;
  button.disabled = true;
  button.textContent = "Checking…";
  try {
    const answer = await post("/search/check", pick(r.id, els.folder.value));
    if (els !== mounted) return;
    checks.set(r.id, answer);
    render();
  } catch (e) {
    if (els !== mounted) return;
    if (button.isConnected) {
      button.disabled = false;
      button.textContent = "Check";
    }
    if (!quiet(e)) toast("Couldn't check this result", "error", reason(e));
  }
}

async function onAdd(button, r, force = false) {
  const mounted = els;
  const parent = els.folder.value;
  button.disabled = true;
  try {
    const answer = await post("/search/add", pick(r.id, parent, force));
    if (els !== mounted) return;
    added.add(r.id);
    if (answer.check) checks.set(r.id, answer.check);
    render();
    toast(`Added ${r.title}`, "ok");
  } catch (e) {
    if (els !== mounted) return;
    if (button.isConnected) button.disabled = false;
    if (quiet(e)) return;
    // 422 on a result that can be added is the release check saying no
    if (e.status === 422 && !force) {
      const ok = await confirm({ title: "Add it anyway?", text: reason(e), verb: "Add anyway" });
      if (ok && els === mounted) return onAdd(button, r, true);
      return;
    }
    toast(`Couldn't add ${r.title}`, "error", reason(e));
  }
}
