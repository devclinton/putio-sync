// Status page: GET /status and GET /arr/status every 3 s, answering "is it working?".
// Feature 033: a Put.io low-space notice, checked once when the page opens.
// Feature 032: the Bandwidth card, with Pause 1 h, Slow 1 h and Resume schedule.

import { arrRuntime, checkDownloadFolder, clearBandwidthOverride, confirmDownloadFolder, get, setBandwidthOverride, syncNow } from "../api.js";
import { describeSource, rate } from "../bandwidth.js";
import { confirm, empty, h, lowDiskBanner, nasBanner, poll, refill, toast, toastError } from "../app.js";
import { confirmError, folderHeadline } from "../download_folder.js";
import { bytes, duration, percent, relative } from "../format.js";
import { storageNotice } from "../storage.js";
import { BADGE, LABEL, STAGES } from "./active.js";

const REFRESH_MS = 3000;

let timer = null;
let syncButton = null;
let summary = null;
let grid = null;
let banner = null;
let diskBanner = null;

export function mount(el) {
  banner = nasBanner(() => timer && timer.now());
  diskBanner = lowDiskBanner();
  syncButton = h("button", { type: "button", class: "btn btn-primary", onclick: onSync }, "Sync now");
  summary = h("p", { class: "muted" }, "Loading…");
  grid = h("div", { class: "grid" });
  el.append(
    h("div", { class: "page-head" }, h("div", {}, h("h1", { text: "Status" }), summary), syncButton),
    storageNotice(),
    banner.el,
    diskBanner.el,
    grid,
  );
  timer = poll(refresh, REFRESH_MS);
}

export function unmount() {
  if (timer) timer.stop();
  timer = null;
  banner = null;
}

async function refresh() {
  let data;
  // The Radarr / Sonarr card is optional: its failure shows in the card only
  const arr = arrRuntime().catch((e) => ({ error: e.error || String(e) }));
  try {
    data = await get("/status");
  } catch (e) {
    if (e.network || e.status === 401 || e.status === 429) throw e;
    summary.replaceChildren(
      h("span", { class: "error-text", text: `Status unavailable: ${e.error}` }),
      " ",
      h("button", { type: "button", class: "btn btn-small", onclick: () => timer && timer.now() }, "Retry"),
    );
    return;
  }
  render(data, await arr);
}

async function onSync() {
  globalThis.putioReport?.({ type: "feature", name: "manual_sync" });
  syncButton.disabled = true;
  try {
    await syncNow();
    toast("Sync started");
  } catch (e) {
    if (e.status === 409) toast("Sync already running");
    else toastError(e);
  }
  if (timer) timer.now();
}

// ---- Rendering --------------------------------------------------------------

function render(s, arr) {
  const reasons = new Map((s.unavailable || []).map((u) => [u.section, u.reason]));
  const syncing = Boolean(s.sync && s.sync.in_progress);
  syncButton.disabled = syncing;
  syncButton.textContent = syncing ? "Syncing…" : "Sync now";

  banner.update(Boolean(s.nas_paused));
  diskBanner.update(s.low_disk, bytes);
  summary.replaceChildren(...headline(s));
  refill(
    grid,
    syncCard(s.sync),
    queueCard(s.queue, reasons.get("queue")),
    activeCard(s.active, reasons.get("active")),
    workersCard(s.workers),
    bandwidthCard(s.bandwidth),
    diskCard(s.disk, reasons.get("disk")),
    watcherCard(s.watcher),
    connectionsCard(s.reachability, s.auth),
    arrCard(arr),
    buildCard(s.build, s.uptime_seconds),
  );
}

/** The one-line answer at the top of the page. */
function headline(s) {
  const r = s.reachability || {};
  let tone = "ok";
  let text = "Running normally";
  const held = folderHeadline(s);
  if (r.database !== "ok") {
    tone = "bad";
    text = "Database unavailable";
  } else if (held) {
    return heldHeadline(held, s.download_folder.path);
  } else if (r.putio === "failed") {
    tone = "bad";
    text = "Last sync failed";
  } else if (s.sync && s.sync.in_progress) {
    tone = "ok";
    text = "Syncing with Put.io";
  } else if (r.putio === "unknown") {
    tone = "warn";
    text = "Waiting for the first sync";
  }
  const dot = h("span", { class: `dot ${tone}` });
  if (r.putio === "failed" && r.database === "ok") {
    return [dot, `${text}. See `, h("a", { href: "#/logs" }, "Logs"), " or run ", h("a", { href: "#/doctor" }, "Doctor"), "."];
  }
  return [dot, text];
}

/** Feature 073: the queue is held because the download folder is not the real one */
function heldHeadline(held, path) {
  const buttons = [h("button", { type: "button", class: "btn btn-small", onclick: onCheckFolder }, "Check now")];
  if (held.confirm) buttons.push(h("button", { type: "button", class: "btn btn-small", onclick: () => onUseFolder(path) }, "Use this folder"));
  return [
    h("span", { class: "dot bad" }),
    h("strong", { text: `${held.text}. ` }),
    held.fix,
    " See ",
    h("a", { href: "#/doctor" }, "Doctor"),
    ". ",
    h("span", { class: "toolbar inline" }, buttons),
  ];
}

async function onCheckFolder() {
  try {
    const folder = await checkDownloadFolder();
    toast(folder.state === "available" ? "The download folder is back; downloads go on." : "Still held: the download folder is not available.", folder.state === "available" ? "ok" : "error");
  } catch (e) {
    toastError(e);
  }
  if (timer) timer.now();
}

async function onUseFolder(path) {
  const ok = await confirm({
    title: `Use ${path} as the download folder?`,
    text: "putio-sync puts a small .putio-sync-folder file there and downloads go on. If this folder is where a share should be mounted, mount the share instead.",
    verb: "Use this folder",
  });
  if (!ok) return;
  try {
    await confirmDownloadFolder();
    toast(`${path} is the download folder; downloads go on.`);
  } catch (e) {
    toast(confirmError(e), "error");
  }
  if (timer) timer.now();
}

function card(title, ...body) {
  return h("section", { class: "card" }, h("h2", { text: title }), ...body);
}

function unavailableText(reason) {
  return reason ? `Unavailable: ${reason}` : "Not available yet. It fills in after the first sync.";
}

function unavailableCard(title, reason) {
  return card(title, h("p", { class: "muted", text: unavailableText(reason) }));
}

function kv(rows) {
  return h(
    "dl",
    { class: "kv" },
    rows.filter(Boolean).map(([k, v]) => [h("dt", { text: k }), h("dd", {}, v)]),
  );
}

function syncCard(sync) {
  if (!sync) return unavailableCard("Sync");
  const o = sync.last_outcome;
  let result;
  if (!o) result = h("span", { class: "muted", text: "No sync yet" });
  else if (o.result === "success") result = [h("span", { class: "dot ok" }), "Succeeded"];
  else result = [h("span", { class: "dot bad" }), "Failed"];

  let next;
  if (sync.in_progress) next = h("span", { class: "badge active", text: "In progress" });
  else if (sync.next_due_at) next = relative(sync.next_due_at);
  else next = h("span", { class: "muted", text: "Not scheduled" });

  const rows = [
    ["Last run", sync.last_started_at ? relative(sync.last_started_at) : "—"],
    ["Result", result],
    sync.last_duration_seconds != null ? ["Took", duration(sync.last_duration_seconds)] : null,
    ["Next run", next],
    sync.interval_seconds ? ["Every", duration(sync.interval_seconds)] : null,
  ];
  let detail = null;
  if (o && o.result === "success") {
    const parts = [`${o.found} found`, `${o.queued} queued`, `${o.skipped} skipped`];
    if (o.blocked) parts.push(`${o.blocked} blocked`);
    if (o.failed) parts.push(`${o.failed} failed`);
    detail = h("p", { class: "muted spaced", text: parts.join(" · ") });
  } else if (o && o.result === "failure") {
    detail = h("p", { class: "error-text spaced", text: o.error });
  }
  return card("Sync", kv(rows), detail);
}

function queueCard(q, reason) {
  if (!q) return unavailableCard("Queue", reason);
  const items = [
    ["Pending", q.pending],
    ["Downloading", q.downloading],
    ["Paused", q.paused],
    ["Completed", q.completed],
    ["Failed", q.failed],
  ];
  if (q.skipped) items.push(["Skipped", q.skipped]);
  return card(
    "Queue",
    h(
      "dl",
      { class: "counts" },
      items.map(([k, v]) => h("div", {}, h("dt", { text: k }), h("dd", { text: String(v) }))),
    ),
  );
}

/** The Active transfers card (feature 039): totals and the busiest few, linking to Active */
function activeCard(a, reason) {
  const section = (...body) => h("section", { class: "card wide" }, h("h2", { text: "Active transfers" }), ...body);
  if (!a) return section(h("p", { class: "muted", text: unavailableText(reason) }));
  if (a.total === 0) {
    return section(empty("Nothing is downloading right now", "Transfers you add on Put.io show up here until their files are downloaded."));
  }
  const parts = [`${a.putio} on Put.io`, `${a.nas} downloading locally`];
  const sentence = h(
    "p",
    {},
    `${a.total} active: ${parts.join(", ")}`,
    a.failed ? [" · ", h("span", { class: "error-text", text: `${a.failed} failed` })] : null,
  );
  const lines = (a.top || []).map((i) =>
    h(
      "li",
      {},
      h("span", { class: "name" }, i.name),
      " ",
      h("span", { class: "badges" }, h("span", { class: "badge", text: STAGES[i.stage] }), h("span", { class: `badge ${BADGE[i.state] || ""}`, text: LABEL[i.state] || i.state })),
      h("span", { class: "muted num" }, ` ${percent(i.percent)}`, i.eta_seconds > 0 ? ` · ${duration(i.eta_seconds)} left` : null),
    ),
  );
  return section(
    sentence,
    h("ul", { class: "lines spaced" }, lines),
    h("p", { class: "spaced" }, h("a", { href: "#/active" }, a.total > lines.length ? `See all ${a.total}` : "See all")),
  );
}

function workersCard(w) {
  if (!w) return unavailableCard("Workers");
  const pct = w.configured ? (100 * w.busy) / w.configured : 0;
  return card(
    "Workers",
    h("p", { class: "big" }, `${w.busy}`, h("span", { class: "unit" }, ` of ${w.configured} busy`)),
    h("div", { class: "bar" }, h("span", { style: `width:${clamp(pct)}%` })),
  );
}

/** The limit in force, why, when it changes, and the daemon's clock (feature 032) */
function bandwidthCard(b) {
  if (!b) return unavailableCard("Bandwidth");
  const next = b.next_change;
  const tone = b.limit === "paused" ? " warn-text" : "";
  const action = (label, title, run, done) =>
    h(
      "button",
      {
        type: "button",
        class: "btn btn-small",
        title,
        onclick: async (ev) => {
          ev.currentTarget.disabled = true;
          try {
            await run();
            toast(done);
          } catch (e) {
            if (e.status !== 401 && e.status !== 429) toastError(e);
          }
          if (timer) timer.now();
        },
      },
      label,
    );
  return card(
    "Bandwidth",
    h("p", { class: `big${tone}` }, rate(b.limit)),
    kv([
      ["Because", describeSource(b.source, b.entry)],
      b.override ? ["Ends", relative(b.override.until)] : null,
      next ? ["Next", `${rate(next.limit)} at ${next.at.replace("T", " ")}`] : null,
      ["Daemon time", `${b.local_time.slice(11, 16)} (UTC${b.utc_offset})`],
    ]),
    h(
      "div",
      { class: "toolbar spaced" },
      action("Pause 1 h", "Stop downloads for an hour", () => setBandwidthOverride("pause"), "Downloads paused for an hour"),
      action("Slow 1 h", `Limit downloads to ${rate(b.slow_limit_bytes_per_sec)} for an hour`, () => setBandwidthOverride("slow"), "Downloads slowed for an hour"),
      b.override ? action("Resume schedule", "End the pause or slow-down now", clearBandwidthOverride, "Following the schedule again") : null,
    ),
  );
}

function diskCard(d, reason) {
  if (!d) return unavailableCard("Disk", reason);
  const used = d.total_bytes ? (100 * (d.total_bytes - d.free_bytes)) / d.total_bytes : 0;
  const tone = used >= 95 ? "bad" : used >= 85 ? "warn" : "";
  return card(
    "Disk",
    h("p", { class: "big" }, bytes(d.free_bytes), h("span", { class: "unit" }, " free")),
    h("p", { class: "muted" }, `of ${bytes(d.total_bytes)} · ${percent(used)} used`),
    h("div", { class: `bar ${tone}` }, h("span", { style: `width:${clamp(used)}%` })),
  );
}

function watcherCard(w) {
  if (!w) return unavailableCard("Watcher");
  return card(
    "Watcher",
    kv([
      ["State", w.configured ? [h("span", { class: "dot ok" }), "On"] : [h("span", { class: "dot" }), "Off"]],
      ["Processed", w.files_processed != null ? String(w.files_processed) : "—"],
    ]),
    w.paths && w.paths.length
      ? h("ul", { class: "paths" }, w.paths.map((p) => h("li", { text: p })))
      : h("p", { class: "muted spaced", text: "No folders configured" }),
  );
}

const REACH = {
  ok: ["ok", "OK"],
  failed: ["bad", "Failed"],
  unknown: ["", "Unknown"],
  unavailable: ["bad", "Unavailable"],
};
const PUTIO_AUTH = { token: "OAuth token", app_password: "App password", none: "Not configured" };

function connectionsCard(r, auth) {
  const dot = (state) => {
    const [tone, label] = REACH[state] || ["", state || "—"];
    return [h("span", { class: `dot ${tone}` }), label];
  };
  return card(
    "Connections",
    kv([
      ["Database", dot(r && r.database)],
      ["Put.io", dot(r && r.putio)],
      auth ? ["Put.io sign-in", PUTIO_AUTH[auth.putio] || auth.putio] : null,
    ]),
  );
}

const ARR_STATES = [
  ["putio", "On Put.io"],
  ["local", "Downloading"],
  ["done", "Done"],
  ["failed", "Failed"],
];

/** Download-client items by state and each *arr's last contact (feature 018, FR-002) */
function arrCard(a) {
  const title = "Radarr / Sonarr";
  if (!a || a.error) return unavailableCard(title, a && a.error);
  if (!a.enabled) {
    return card(
      title,
      h("p", { class: "muted" }, "The download client is off. ", h("a", { href: "#/settings/integrations?field=arr-enabled", text: "Turn it on in Settings" })),
    );
  }
  const seen = a.clients_seen.length
    ? a.clients_seen.map((c) => [`${c.agent} last contact`, relative(c.last_contact)])
    : [["Last contact", "never"]];
  return card(title, kv([...ARR_STATES.map(([k, label]) => [label, String(a.items[k] ?? 0)]), ...seen]));
}

function buildCard(build, uptime) {
  return card(
    "Daemon",
    kv([
      ["Version", build ? h("a", { href: "#/news", title: "What's new", text: build.version }) : "—"],
      build && build.commit && build.commit !== "unknown" ? ["Commit", build.commit.slice(0, 12)] : null,
      ["Uptime", duration(uptime)],
    ]),
  );
}

function clamp(x) {
  const n = Number(x);
  if (!Number.isFinite(n)) return 0;
  return Math.max(0, Math.min(100, n)).toFixed(1);
}
