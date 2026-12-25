// Downloads section (feature 046): the Download settings group shown as three cards, each
// saving its own fields on top of the rest of the group. The bandwidth schedule is feature 032.
// Stream mode (feature 022) warns when the media server can't show the streamed files.
// Download hours and the disk pause are feature 064.

import { confirmDownloadFolder, get, put } from "../api.js";
import { entryFromRow, move, rowFromEntry } from "../bandwidth.js";
import { windowEntry, windowRow } from "../download_limits.js";
import { confirm, docs, h, toast } from "../app.js";
import { confirmError, needsFolderConfirm } from "../download_folder.js";
import { layoutBody, layoutExamples, layoutOf } from "../layout.js";
import { fixMediaServer, gapText, mediaServerGap, streamUsed } from "../stream_mode.js";
import { groupCard } from "./form.js";
import { cards as subtitleCards } from "./subtitles.js";
import { cards as translationCards } from "./translation.js";

// Field kinds: b checkbox, n number, n? number or empty, s text, s? text or empty,
// l one entry per line, or an array of <select> values.
const DOWNLOAD = {
  id: "download",
  key: "download",
  part: true,
  title: "Downloads",
  fields: [
    ["workers", "Workers", "Downloads that run at once", "n", 1],
    ["target_directory", "Download folder", "Where files are saved", "s"],
    ["require_folder_marker", "Require folder marker", "Hold downloads until the folder has its .putio-sync-folder file, so an unmounted share is never filled", "b"],
    ["max_retries", "Retries", "Attempts after a failed download", "n", 0],
    ["sort_order", "Sort order", "Order new files are queued in", ["ByDate", "ByName", "ByExtension", "BySize"]],
    ["on_existing", "When a file already exists", null, [
      ["resume", "Resume", "Finish a partial file, skip a complete one; a different file is kept and the new one saved as name (1)"],
      ["overwrite", "Overwrite", "Replace it with the Put.io copy once the download completes"],
      ["keep_both", "Keep both", "Keep it and save the new file as name (1), (2)…"],
    ]],
    ["resume_enabled", "Resume", "Continue a partial download from where it stopped; off starts it again", "b"],
    ["delete_after_download", "Delete from Put.io", "Remove each file from Put.io once downloaded", "b"],
    ["delete_empty_folders", "Delete empty folders", "Remove Put.io folders left empty", "b"],
    ["min_free_space_mb", "Minimum free space (MB)", "New downloads wait while the download folder has less free space; 0 turns it off", "n", 0],
    ["buffer_size_mb", "Buffer (MB)", "Write buffer per download", "n", 1],
    ["chunk_size_mb", "Chunk size (MB)", "Empty downloads each file in one request", "n?", 1],
    ["retry_initial_delay_secs", "First retry delay (s)", "Doubles on each retry", "n", 0],
    ["progress_style", "Progress style", "Console progress bars", ["PerFile", "Overall", "Individual", "Rotating", "None"]],
    ["reverse_sort", "Reverse sort", "Queue in the opposite order", "b"],
  ],
  advanced: ["buffer_size_mb", "chunk_size_mb", "retry_initial_delay_secs", "progress_style", "reverse_sort"],
  beforeSave: folderBeforeSave,
};

// Feature 073: a new download folder gets its .putio-sync-folder file before it is saved
async function folderBeforeSave(body, data) {
  if (!needsFolderConfirm(body, data)) return true;
  const path = body.target_directory.trim();
  const ok = await confirm({
    title: `Use ${path} as the download folder?`,
    text: "putio-sync will put a small .putio-sync-folder file there. If a share should be mounted there, mount it first.",
    verb: "Use this folder",
  });
  if (!ok) return false;
  try {
    await confirmDownloadFolder(path);
  } catch (e) {
    toast(confirmError(e), "error");
    return false;
  }
  return true;
}

// Plan 60: `[download.layout]`. The four values are one `layout` object in the group's
// body, so the card draws them itself; the catalog lists them under these names, which
// are also the inputs' ids (set-download-layout-tv, …).
const LAYOUT_FIELDS = [
  ["layout-tv", "Tidy folders for TV episodes", "Save each episode as Show/Season 01/Show - S01E02 in the TV folder", "b"],
  ["layout-tv_folder", "TV folder", "Inside the download folder; empty is the download folder itself", "s?"],
  ["layout-movies", "Tidy folders for movies", "Save each movie as Movie (Year)/Movie (Year) in the movies folder", "b"],
  ["layout-movies_folder", "Movies folder", "Inside the download folder; empty is the download folder itself", "s?"],
];
const LAYOUT = {
  id: "layout",
  key: "download",
  part: true,
  title: "Tidy folders",
  fields: [],
  owns: ["layout"],
  extra: (data) => {
    const editor = layoutEditor(layoutOf(data));
    return { nodes: editor.node, read: () => ({ layout: editor.read() }) };
  },
};

/** Two switches, two folder names and where an episode and a film would land */
function layoutEditor(layout) {
  const row = { ...layout };
  // Not role=status: form.js finds the card's message line by that role
  const examples = h("div", { class: "spaced", "aria-live": "polite" });
  const show = () => {
    const lines = layoutExamples(layoutBody(row));
    examples.replaceChildren(
      lines.length ? h("p", { class: "muted", text: "New downloads land like this, inside the download folder:" }) : h("p", { class: "muted", text: "Off: each download lands where it sat on Put.io, under its release name." }),
      ...lines.map((line) => h("p", {}, h("code", { text: line }))),
    );
  };
  const [tv, tvFolder, movies, moviesFolder] = LAYOUT_FIELDS;
  const check = ([name, label, hint], key) => {
    const id = `set-download-${name}`;
    const input = h("input", { type: "checkbox", id, checked: Boolean(row[key]), onchange: (ev) => ((row[key] = ev.currentTarget.checked), show()) });
    return h("label", { class: "field check", for: id }, input, h("span", {}, label, h("small", { text: hint })));
  };
  const text = ([name, label, hint], key) => {
    const id = `set-download-${name}`;
    const input = h("input", { class: "input", id, type: "text", autocomplete: "off", spellcheck: "false", oninput: (ev) => ((row[key] = ev.currentTarget.value), show()) });
    input.value = row[key];
    return h("label", { class: "field", for: id }, h("span", { text: label }), input, h("small", { text: hint }));
  };
  show();
  const node = h(
    "div",
    {},
    h("p", { class: "muted" }, "The show, season, episode, film and year are read from the release name. A file that reads as neither stays where Put.io had it, Radarr's and Sonarr's files keep their path, and files already downloaded are not moved. A change applies from the next download. ", docs("configuration", "tidy-folders-for-downloads", "Guide")),
    h("div", { class: "fields" }, check(tv, "tv"), text(tvFolder, "tv_folder"), check(movies, "movies"), text(moviesFolder, "movies_folder")),
    examples,
  );
  return { node, read: () => layoutBody(row) };
}
const BANDWIDTH = {
  id: "bandwidth",
  key: "download",
  part: true,
  title: "Bandwidth",
  fields: [
    ["bandwidth_limit_bytes_per_sec", "Bandwidth limit (bytes/s)", "Outside the schedule below; empty for unlimited", "n?", 1],
    ["slow_limit_bytes_per_sec", "Slow limit (bytes/s)", "Used by Slow 1 h on the Status page; 1048576 is 1 MB/s", "n", 1],
  ],
  advanced: ["slow_limit_bytes_per_sec"],
  owns: ["bandwidth_schedule"],
  extra: (data) => {
    const schedule = scheduleEditor(data.bandwidth_schedule || []);
    return { nodes: schedule.node, read: () => ({ bandwidth_schedule: schedule.read() }) };
  },
};
const HOURS = {
  id: "hours",
  key: "download",
  part: true,
  title: "Download hours and disk pause",
  fields: [
    ["pause_free_space_mb", "Pause below free space (MB)", "Every download pauses while the download folder has less free space, running ones too; 0 turns it off", "n", 0],
    ["resume_free_space_mb", "Resume at free space (MB)", "A pause ends once this much is free; 0 means 1024 MB above the pause level", "n", 0],
  ],
  owns: ["windows"],
  extra: (data) => {
    const hours = windowEditor(data.windows || []);
    return { nodes: hours.node, read: () => ({ windows: hours.read() }) };
  },
};
const STREAM = {
  id: "stream",
  key: "download",
  part: true,
  title: "Stream mode",
  fields: [
    ["mode", "Mode", null, [
      ["download", "Download", "Save files to the download folder"],
      ["stream", "Stream from Put.io", "Keep files on Put.io and play them through the media server; Radarr and Sonarr still download. Folder rules can set either mode per folder."],
    ]],
    ["stream_mp4", "Ask for MP4 versions", "In stream mode, ask Put.io to convert videos that aren't MP4, so every player can play them", "b"],
  ],
  extra: (data) => ({ nodes: mediaServerWarning(data), read: () => ({}) }),
};

/** Shown when the saved settings stream but the media server can't show the files */
function mediaServerWarning(download) {
  const box = h("div", { class: "spaced", role: "status" });
  const check = async () => {
    if (!streamUsed(download)) return box.replaceChildren();
    let dlna;
    try {
      dlna = await get("/settings/media-server");
    } catch {
      return box.replaceChildren();
    }
    const gap = mediaServerGap(dlna);
    if (!gap) return box.replaceChildren();
    const fix = h("button", { type: "button", class: "btn btn-small" }, "Turn on the media server for Put.io");
    fix.addEventListener("click", async () => {
      fix.disabled = true;
      try {
        const r = await put("/settings/media-server", fixMediaServer(dlna));
        toast(r.message);
        await check();
      } catch (e) {
        if (e.status !== 401 && e.status !== 429) toast("Couldn't change the media server", "error", e.error || String(e));
        fix.disabled = false;
      }
    });
    box.replaceChildren(h("p", { class: "warn-text", text: gapText(gap) }), fix);
  };
  check();
  return box;
}

const VERIFY = {
  id: "verify",
  key: "download",
  part: true,
  title: "Verification",
  fields: [
    ["verify", "Verify downloads", "Check each file against Put.io's CRC32 (or size) before it is finished", "b"],
    ["verify_max_redownloads", "Re-downloads on a mismatch", "Then the download fails; 0 to 5", "n", 0, 5],
    ["verify_read_limit_mb_per_sec", "Verify read limit (MB/s)", "How fast a verify run reads files from disk; 1 to 10000", "n", 1, 10000],
    ["verify_follow_bandwidth_pause", "Pause verify runs with downloads", "A verify run waits while the bandwidth schedule pauses downloads", "b"],
  ],
  advanced: ["verify_max_redownloads", "verify_read_limit_mb_per_sec", "verify_follow_bandwidth_pause"],
};

/** The groups whose fields the settings catalog lists (061) */
export const groups = [DOWNLOAD, { ...LAYOUT, fields: LAYOUT_FIELDS }, STREAM, BANDWIDTH, HOURS, VERIFY];
export const cards = (ctx) => [...[DOWNLOAD, LAYOUT, STREAM, BANDWIDTH, HOURS, VERIFY].map((g) => groupCard(g, ctx)), ...subtitleCards(ctx), ...translationCards(ctx)];

const LIMIT_KINDS = [
  ["rate", "MB/s"],
  ["unlimited", "Unlimited"],
  ["paused", "Paused"],
];

/**
 * The bandwidth schedule (feature 032): rows of days, start, end and limit, checked in
 * order; the first row containing the daemon's local time wins.
 */
function scheduleEditor(entries) {
  let rows = entries.map(rowFromEntry);
  const body = h("tbody");
  const table = h(
    "table",
    { class: "table override-table schedule-table" },
    h("thead", {}, h("tr", {}, ["Days", "Start", "End", "Limit", ""].map((t) => h("th", { text: t })))),
    body,
  );
  const none = h("p", { class: "muted", text: "No entries: the bandwidth limit above applies all day." });
  const changed = () => table.closest("form")?.dispatchEvent(new Event("change"));
  const input = (row, key, label, placeholder) =>
    h("input", { class: "input", value: row[key], placeholder, "aria-label": label, autocomplete: "off", spellcheck: "false", oninput: (ev) => (row[key] = ev.currentTarget.value) });
  const draw = () => {
    body.replaceChildren(
      ...rows.map((row, i) => {
        const mbs = input(row, "mbs", "Limit in MB/s", "5");
        mbs.type = "number";
        mbs.min = "0.01";
        mbs.step = "any";
        mbs.hidden = row.kind !== "rate";
        const kind = h(
          "select",
          { class: "input", "aria-label": "Limit", onchange: (ev) => ((row.kind = ev.currentTarget.value), (mbs.hidden = row.kind !== "rate")) },
          LIMIT_KINDS.map(([v, t]) => h("option", { value: v, selected: row.kind === v, text: t })),
        );
        const button = (text, label, onclick, disabled = false) => h("button", { type: "button", class: "btn btn-small", "aria-label": label, disabled, onclick }, text);
        const redraw = (next) => () => {
          rows = next();
          draw();
          changed();
        };
        return h(
          "tr",
          {},
          h("td", { "data-label": "Days" }, input(row, "days", "Days", "daily, mon-fri, sat,sun")),
          h("td", { class: "time", "data-label": "Start" }, input(row, "start", "Start", "01:00")),
          h("td", { class: "time", "data-label": "End" }, input(row, "end", "End", "07:00")),
          h("td", { class: "limit", "data-label": "Limit" }, h("div", { class: "toolbar" }, kind, mbs)),
          h(
            "td",
            { class: "actions-cell" },
            button("↑", `Move entry ${i + 1} up`, redraw(() => move(rows, i, -1)), i === 0),
            button("↓", `Move entry ${i + 1} down`, redraw(() => move(rows, i, 1)), i === rows.length - 1),
            button("Remove", `Remove entry ${i + 1}`, redraw(() => rows.filter((_, j) => j !== i))),
          ),
        );
      }),
    );
    table.hidden = !rows.length;
    none.hidden = rows.length > 0;
  };
  draw();
  const add = () => {
    rows = [...rows, { days: "daily", start: "01:00", end: "07:00", kind: "unlimited", mbs: "" }];
    draw();
    changed();
    body.lastChild.querySelector("input").focus();
  };
  const node = h(
    "div",
    { class: "spaced" },
    h("h3", { class: "sub", text: "Bandwidth schedule" }),
    h("p", { class: "muted", text: "In the daemon's local time (see Daemon time on the Status page). The first matching entry wins; an end before the start runs past midnight." }),
    table,
    none,
    h("button", { type: "button", class: "btn btn-small spaced", onclick: add }, "Add entry"),
  );
  return { node, read: () => rows.map(entryFromRow) };
}

/**
 * Download hours (feature 064): rows of days, start and end. Downloads run only inside
 * one of them; with no rows they run at any time.
 */
function windowEditor(entries) {
  let rows = entries.map(windowRow);
  const body = h("tbody");
  const table = h(
    "table",
    { class: "table override-table schedule-table" },
    h("thead", {}, h("tr", {}, ["Days", "Start", "End", ""].map((t) => h("th", { text: t })))),
    body,
  );
  const none = h("p", { class: "muted", text: "No hours set: downloads run at any time." });
  const changed = () => table.closest("form")?.dispatchEvent(new Event("change"));
  const input = (row, key, label, placeholder) =>
    h("input", { class: "input", value: row[key], placeholder, "aria-label": label, autocomplete: "off", spellcheck: "false", oninput: (ev) => (row[key] = ev.currentTarget.value) });
  const draw = () => {
    body.replaceChildren(
      ...rows.map((row, i) =>
        h(
          "tr",
          {},
          h("td", { "data-label": "Days" }, input(row, "days", "Days", "daily, mon-fri, sat,sun")),
          h("td", { class: "time", "data-label": "Start" }, input(row, "start", "Start", "23:00")),
          h("td", { class: "time", "data-label": "End" }, input(row, "end", "End", "07:00")),
          h(
            "td",
            { class: "actions-cell" },
            h(
              "button",
              {
                type: "button",
                class: "btn btn-small",
                "aria-label": `Remove hours ${i + 1}`,
                onclick: () => {
                  rows = rows.filter((_, j) => j !== i);
                  draw();
                  changed();
                },
              },
              "Remove",
            ),
          ),
        ),
      ),
    );
    table.hidden = !rows.length;
    none.hidden = rows.length > 0;
  };
  draw();
  const add = () => {
    rows = [...rows, { days: "daily", start: "23:00", end: "07:00" }];
    draw();
    changed();
    body.lastChild.querySelector("input").focus();
  };
  const node = h(
    "div",
    { class: "spaced" },
    h("h3", { class: "sub", text: "Download hours" }),
    h("p", { class: "muted", text: "Downloads run only inside these hours, in the daemon's local time (see Daemon time on the Status page); outside them the queue waits and running downloads pause. An end before the start runs past midnight." }),
    table,
    none,
    h("button", { type: "button", class: "btn btn-small spaced", onclick: add }, "Add hours"),
  );
  return { node, read: () => rows.map(windowEntry) };
}
