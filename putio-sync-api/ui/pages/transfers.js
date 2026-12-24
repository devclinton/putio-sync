// Transfers page: Put.io transfers polled every 5 s, an add form (magnet/URL or a
// .torrent file), retry for a failed transfer, and remove with confirmation. Put.io has
// no pause or resume, so there is no start/stop. Feature 007: a Stalled badge on
// transfers the daemon saw stop making progress, Copy magnet, and Re-add (cancel, then
// add the same magnet again) for stalled ones. Feature 008: tick rows (or Select all) to
// retry or remove several at once, and clear completed, failed or all finished transfers
// (a dry run for the count, a confirm, then one clean on Put.io). Feature 045: filter by
// name (globs with AND, OR and NOT) and sort by a heading; Select all takes what is shown.

import { del, get, post } from "../api.js";
import { confirm, copyText, empty, h, poll, refill, toast } from "../app.js";
import { bytes, duration, percent, speed, utc } from "../format.js";
import { listControls } from "../listctl.js";
import { chooseButton, pickFromList } from "../pick_dialog.js";
import { NOT_AVAILABLE, gate, has, loadProviders, onProvider, providerLabel, providerOf, several } from "../provider.js";
import { selection } from "../select.js";

const REFRESH_MS = 5000;
const BADGE = { DOWNLOADING: "active", COMPLETED: "ok", SEEDING: "ok", ERROR: "bad", FAILED: "bad", WAITING: "warn", IN_QUEUE: "warn" };
// States Put.io can retry (`POST /transfers/retry`)
const RETRYABLE = new Set(["ERROR", "FAILED"]);

let timer = null;
let seq = 0;
let els = null;
let shown = null;
let sel = null;
let current = [];
let ctl = null;

const COLUMNS = {
  name: { label: "Name", value: (t) => t.name },
  status: { label: "Status", value: (t) => String(t.status || "").toLowerCase() },
  progress: { label: "Progress", value: (t) => Number(t.percent_done) || 0 },
  size: { label: "Size", value: (t) => t.size },
  added: { label: "Added", value: (t) => (t.created_at ? Date.parse(utc(t.created_at)) : null) },
};

// Clear buttons: status group sent to the API, button text, what the toast calls them
const CLEARS = [
  { status: "completed", label: "Clear completed", what: "completed" },
  { status: "failed", label: "Clear failed", what: "failed" },
  { status: "finished", label: "Clear all finished", what: "finished" },
];

// The transfer an Active row links to (`?id=`): highlighted, and scrolled to once
// The provider in use (069); null until /status answers, which reads as Put.io
let provider = null;
// Every provider in use (071); with several, rows carry `provider` and can be filtered
let providers = [];
let target = null;
let scrolled = false;

export function mount(el, { query } = {}) {
  shown = null;
  const id = query && query.get("id");
  target = id && /^\d+$/.test(id) ? Number(id) : null;
  scrolled = false;
  // A filter or sort change redraws the last list at once
  ctl = listControls({ name: "transfers", optional: { status: "Status", progress: "Progress", size: "Size", speed: "Speed" }, query, columns: COLUMNS, onChange: () => ((shown = null), els && render(current)) });
  els = {
    url: h("input", { type: "text", class: "input grow", name: "url", placeholder: "Magnet link or torrent URL", "aria-label": "Magnet link or torrent URL", autocomplete: "off" }),
    file: h("input", { type: "file", class: "input", accept: ".torrent,application/x-bittorrent", "aria-label": "Torrent file" }),
    add: h("button", { type: "submit", class: "btn btn-primary" }, "Add"),
    // 070: pick the files before anything downloads
    choose: h("input", { type: "checkbox" }),
    // 071: which provider a new transfer goes to, and which provider's rows are shown
    to: h("select", { class: "input", "aria-label": "Add to provider", hidden: true }),
    only: h("select", { class: "input", "aria-label": "Show the transfers of", hidden: true, onchange: () => ((shown = null), render(current)) }),
    list: h("section", { class: "card wide" }, h("p", { class: "muted", text: "Loading…" })),
  };
  current = [];
  sel = selection({
    actions: [
      (els.retry = h("button", { type: "button", class: "btn btn-small", onclick: onRetrySelected }, "Retry")),
      h("button", { type: "button", class: "btn btn-small", onclick: onRemoveSelected }, "Remove"),
    ],
  });
  const clears = CLEARS.map((c) => h("button", { type: "button", class: "btn", title: `Remove ${c.what} transfers from the Put.io transfer list; their files stay in your account`, onclick: (ev) => onClear(ev.currentTarget, c) }, c.label));
  el.append(
    h("div", { class: "page-head" }, h("h1", { text: "Transfers" }), h("div", { class: "toolbar" }, ...clears)),
    h(
      "div",
      { class: "stack" },
      h("form", { class: "card add-form", onsubmit: onAdd }, h("h2", { text: "Add a transfer" }), h("div", { class: "toolbar" }, els.url, els.file, els.to, els.add),
        h("label", { class: "pick-later" }, els.choose, h("span", {}, "Choose files first", h("small", { class: "muted block", text: "A .torrent file shows its files before it is added. A magnet link or URL is added and held: nothing of it downloads until you choose its files here, once Put.io has listed them." }))),
      ),
      h("div", { class: "toolbar" }, ctl.filter, els.only, ctl.menu, ctl.chooser),
      els.list,
    ),
  );
  // 069: what this provider cannot do is switched off; the rows are drawn again without
  // their Retry and Re-add
  const mounted = els;
  loadProviders().then((all) => {
    if (els !== mounted) return;
    providers = all;
    const p = all[0] || null;
    provider = p;
    // With several providers, what each row can do is decided by the provider it is on
    const any = (feature) => all.some((x) => has(x, feature));
    if (!any("clean_transfers")) gate(p, "clean_transfers", ...clears);
    if (!any("torrent_file")) gate(p, "torrent_file", els.file);
    if (!any("retry_transfer")) gate(p, "retry_transfer", els.retry);
    if (several(all)) {
      els.to.replaceChildren(...all.map((x, i) => h("option", { value: x.name, text: i === 0 ? `${x.label} (default)` : x.label })));
      els.only.replaceChildren(h("option", { value: "", text: "All providers" }), ...all.map((x) => h("option", { value: x.name, text: x.label })));
      els.to.hidden = false;
      // A .torrent file can be sent only to a provider that takes one
      const fileFits = () => {
        const fits = has(all.find((x) => x.name === els.to.value) || p, "torrent_file");
        els.file.disabled = !fits;
        els.file.title = fits ? "" : NOT_AVAILABLE;
      };
      els.to.addEventListener("change", fileFits);
      fileFits();
      els.only.hidden = false;
    }
    // Drawn again with each row's provider, once the list has been drawn at all
    if (shown !== null) ((shown = null), render(current));
  });
  timer = poll(load, REFRESH_MS);
}

export function unmount() {
  if (timer) timer.stop();
  timer = null;
  els = null;
  sel = null;
  ctl = null;
  seq += 1;
}

// ---- Data -------------------------------------------------------------------

async function load() {
  const mine = ++seq;
  let res;
  try {
    res = await get("/putio/transfers");
  } catch (e) {
    if (mine !== seq || !els) return;
    if (e.network || e.status === 401 || e.status === 429) throw e;
    // Keep polling; the Retry button refreshes at once
    shown = null;
    els.list.replaceChildren(
      h("h2", { text: "Can't list transfers" }),
      h("p", { class: "error-text", text: reason(e) }),
      h("button", { type: "button", class: "btn spaced", onclick: refresh }, "Retry"),
    );
    return;
  }
  if (mine !== seq || !els) return;
  render(res.items || []);
}

function refresh() {
  load().catch(() => {});
}

function reason(e) {
  return e.details ? `${e.error}: ${e.details}` : e.error;
}

// ---- Actions ----------------------------------------------------------------

async function act(button, what, fn) {
  if (button) button.disabled = true;
  try {
    const res = await fn();
    toast((res && res.message) || "Done");
  } catch (e) {
    if (e.status !== 401 && e.status !== 429) toast(`Couldn't ${what}`, "error", reason(e));
  }
  if (button && button.isConnected) button.disabled = false;
  refresh();
}

/** A file's bytes as base64, without the `data:...;base64,` prefix. */
function base64(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).replace(/^data:[^,]*,/, ""));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}

async function onAdd(ev) {
  ev.preventDefault();
  const url = els.url.value.trim();
  const file = els.file.files[0];
  if (!url && !file) {
    toast("Paste a magnet link or URL, or choose a .torrent file", "error");
    return;
  }
  els.add.disabled = true;
  try {
    const body = file ? { file_data: await base64(file) } : { url };
    if (!els.to.hidden && els.to.value) body.provider = els.to.value;
    let held = false;
    if (els.choose.checked && file) {
      const preview = await post("/putio/transfers/preview", { file_data: body.file_data });
      const choice = await pickFromList(preview);
      if (!choice) {
        if (els) els.add.disabled = false;
        return;
      }
      body.choice = choice;
    } else if (els.choose.checked) {
      body.choose_first = true;
      held = true;
    }
    const t = await post("/putio/transfers", body);
    toast(`Added ${(t && t.name) || "transfer"}`, "ok", held ? "Nothing of it downloads until you choose its files: use Choose files on its row once Put.io has listed them." : null);
    if (els) {
      els.url.value = "";
      els.file.value = "";
      els.choose.checked = false;
    }
  } catch (e) {
    if (e.status !== 401 && e.status !== 429) toast("Couldn't add the transfer", "error", reason(e && e.error ? e : { error: String(e) }));
  }
  if (els) els.add.disabled = false;
  refresh();
}

function onRetry(button, t) {
  return act(button, `retry ${t.name}`, async () => {
    await post(`/putio/transfers/${t.id}/retry`);
    return { message: `Retrying ${t.name}` };
  });
}

async function onCopyMagnet(t) {
  try {
    await copyText(t.magnet);
    toast("Magnet link copied");
  } catch {
    toast("Couldn't copy; here is the magnet link", "error", t.magnet);
  }
}

async function onReadd(button, t) {
  const ok = await confirm({
    title: "Re-add transfer",
    text: `Re-add ${t.name}? Put.io will cancel it and start it again from the same magnet link, usually from 0%.`,
    verb: "Re-add",
  });
  if (!ok) return;
  await act(button, `re-add ${t.name}`, async () => {
    const res = await post(`/putio/transfers/${t.id}/readd`);
    return { message: `Re-added ${(res && res.transfer && res.transfer.name) || t.name}` };
  });
}

async function onRemove(button, t) {
  const ok = await confirm({ title: "Remove transfer", text: `Remove transfer ${t.name}?`, verb: "Remove" });
  if (ok) await act(button, `remove ${t.name}`, () => del(`/putio/transfers/${t.id}`));
}

const plural = (n, one, many) => `${n} ${n === 1 ? one : many}`;
const SHOWN_NAMES = 5;

/** Up to five names, then "and N more". */
function some(names) {
  const more = names.length > SHOWN_NAMES ? `, and ${names.length - SHOWN_NAMES} more` : "";
  return names.slice(0, SHOWN_NAMES).join(", ") + more;
}

const selectedTransfers = () => current.filter((t) => sel.has(t.id));

/** Run a bulk action with the bar disabled; clears the selection and refreshes after. */
async function bulk(what, fn) {
  const page = sel;
  page.busy(true);
  try {
    await fn();
    page.clear();
  } catch (e) {
    if (e.status !== 401 && e.status !== 429) toast(`Couldn't ${what}`, "error", reason(e));
  } finally {
    page.busy(false);
  }
  refresh();
}

/** Retry the selected transfers Put.io can retry; one toast with what it refused. */
function onRetrySelected() {
  const picked = selectedTransfers().filter((t) => RETRYABLE.has(String(t.status || "").toUpperCase()));
  if (picked.length === 0) {
    toast("None of the selected transfers has failed, so there is nothing to retry", "error");
    return;
  }
  return bulk("retry the transfers", async () => {
    const r = await post("/putio/transfers/retry", { transfer_ids: picked.map((t) => t.id) });
    const names = new Map(picked.map((t) => [t.id, t.name]));
    const failed = r.failed || [];
    toast(
      `Retrying ${plural((r.retried || []).length, "transfer", "transfers")}`,
      failed.length ? "error" : "ok",
      failed.length ? `Put.io refused ${some(failed.map((f) => `${names.get(f.id) || f.id} (${f.error})`))}` : null,
    );
  });
}

async function onRemoveSelected() {
  const picked = selectedTransfers();
  const n = picked.length;
  const ok = await confirm({ title: "Remove transfers", text: `Remove ${plural(n, "transfer", "transfers")} (${some(picked.map((t) => t.name))})? Put.io stops any that are still running.`, verb: "Remove" });
  if (!ok || !sel) return;
  await bulk("remove the transfers", async () => {
    const r = await post("/putio/transfers/remove", { transfer_ids: picked.map((t) => t.id) });
    toast((r && r.message) || `Removed ${plural(n, "transfer", "transfers")}`);
  });
}

/** Dry run for the count, confirm, then clear; nothing to clear → a toast only. */
async function onClear(button, { status, what }) {
  button.disabled = true;
  try {
    const preview = await post("/putio/transfers/clear", { status, dry_run: true });
    const n = preview.count;
    if (n === 0) {
      toast(`No ${what} transfers to clear`);
      return;
    }
    const ok = await confirm({
      title: "Clear transfers",
      text: `Clear ${plural(n, `${what} transfer`, `${what} transfers`)} (${some(preview.transfers.map((t) => t.name))}) from the Put.io transfer list? Their files stay in your Put.io account.`,
      verb: "Clear",
    });
    if (!ok) return;
    const r = await post("/putio/transfers/clear", { status, dry_run: false });
    toast(`Cleared ${plural(r.count, "transfer", "transfers")}`);
  } catch (e) {
    if (e.status !== 401 && e.status !== 429) toast(`Couldn't clear ${what} transfers`, "error", reason(e));
  } finally {
    if (button.isConnected) button.disabled = false;
  }
  refresh();
}

// ---- Rendering --------------------------------------------------------------

function render(list) {
  const text = JSON.stringify(list);
  if (shown === text) return;
  shown = text;
  current = list;
  const rows = ctl.apply(onProvider(list, els.only.value));
  // The selection survives a refresh for transfers still listed and shown
  sel.reset(rows.map((t) => t.id));
  if (rows.length === 0) {
    els.list.replaceChildren(
      h("h2", { text: "Transfers" }),
      list.length ? empty("Nothing matches the filter", "Try fewer terms, or * around a word.") : empty("No transfers on Put.io", "Transfers you add on Put.io show up here."),
    );
    sel.update();
    return;
  }
  refill(
    els.list,
    h("h2", { text: `Transfers (${ctl.filtering ? `${rows.length} of ${list.length}` : list.length})` }),
    sel.bar,
    h(
      "table",
      { class: "table" },
      h(
        "thead",
        {},
        h("tr", {}, h("th", { class: "select-cell" }, h("span", { class: "visually-hidden", text: "Select" })), ctl.th("name"), ctl.th("status"), ctl.th("progress"), ctl.th("size", { class: "right" }), ctl.shows("speed") ? h("th", { class: "right", text: "Speed" }) : null, h("th", { class: "right", text: "Actions" })),
      ),
      h("tbody", {}, rows.map(row)),
    ),
  );
  sel.update();
  if (target != null && !scrolled) {
    const mark = els.list.querySelector("tr.highlight");
    if (mark) {
      scrolled = true;
      mark.scrollIntoView({ block: "center" });
    }
  }
}

function row(t) {
  const s = String(t.status || "").toUpperCase();
  const pct = Math.max(0, Math.min(100, Number(t.percent_done) || 0));
  const stall = t.stall;
  const retries = has(providerOf(providers, t, provider), "retry_transfer");
  const on = providerLabel(providers, t);
  return h(
    "tr",
    { class: t.id === target ? "highlight" : null, "aria-current": t.id === target ? "true" : null },
    sel.box(t.id, { label: `Select ${t.name}` }),
    h(
      "td",
      { class: "name-cell name", "data-label": "Name" },
      t.name,
      on ? h("span", { class: "badge", title: "The provider it is on", text: on }) : null,
      t.error_message ? h("small", { class: "error-text block", text: t.error_message }) : null,
      stall ? h("small", { class: "warn-text block", text: `No progress for ${duration(stall.seconds)}: ${stall.reason}` }) : null,
      // 070: its files were picked by hand, or wait for that
      t.choice === "pending" ? h("small", { class: "warn-text block", text: "Waiting for you to choose its files; nothing of it downloads until then." }) : null,
      t.choice === "chosen" ? h("small", { class: "muted block", text: "You chose its files; the folder rules don't decide for it." }) : null,
    ),
    !ctl.shows("status") ? null : h(
      "td",
      { "data-label": "Status" },
      h(
        "div",
        { class: "badges" },
        h("span", { class: `badge ${BADGE[s] || ""}`, text: s.toLowerCase().replace(/_/g, " ") || "—" }),
        stall ? h("span", { class: "badge warn", title: stall.reason, text: `stalled ${duration(stall.seconds)}` }) : null,
      ),
    ),
    !ctl.shows("progress") ? null : h("td", { class: "num", "data-label": "Progress" }, h("div", {}, percent(pct), h("div", { class: "bar" }, h("span", { style: `width:${pct}%` })))),
    ctl.shows("size") ? h("td", { class: "num right", "data-label": "Size", text: bytes(t.size) }) : null,
    ctl.shows("speed") ? h("td", { class: "num right", "data-label": "Speed", text: t.down_speed ? speed(t.down_speed) : "—" }) : null,
    h(
      "td",
      { class: "actions-cell", "data-label": "Actions" },
      h(
        "div",
        { class: "row-actions" },
        retries && RETRYABLE.has(s) ? h("button", { type: "button", class: "btn btn-small", "aria-label": `Retry ${t.name}`, onclick: (ev) => onRetry(ev.currentTarget, t) }, "Retry") : null,
        retries && stall && t.magnet ? h("button", { type: "button", class: "btn btn-small", "aria-label": `Re-add ${t.name}`, onclick: (ev) => onReadd(ev.currentTarget, t) }, "Re-add") : null,
        chooseButton(t.id, t.name, refresh),
        t.magnet ? h("button", { type: "button", class: "btn btn-small", "aria-label": `Copy magnet link of ${t.name}`, onclick: () => onCopyMagnet(t) }, "Copy magnet") : null,
        h("button", { type: "button", class: "btn btn-small", "aria-label": `Remove ${t.name}`, onclick: (ev) => onRemove(ev.currentTarget, t) }, "Remove"),
      ),
    ),
  );
}
