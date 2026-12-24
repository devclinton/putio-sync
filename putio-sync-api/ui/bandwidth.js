// Bandwidth schedules (feature 032): limits for people, and the rows of the Settings
// schedule editor to and from `[download] bandwidth_schedule` entries. No DOM here, so
// tests/ui/bandwidth.test.mjs runs it in node.

import { get as displayChoice } from "./display.js";

// The schedule editor's MB/s field is the config's unit, whatever sizes are shown in
const MIB = 1048576;

/** A limit for people: "Unlimited", "Paused", "5.0 MB/s", "512 KB/s"; in 1000s ("kB/s")
 * when that is the chosen size unit (display.js) */
export function rate(limit) {
  if (limit == null || limit === "unlimited") return "Unlimited";
  if (limit === "paused" || limit === 0) return "Paused";
  const n = Number(limit);
  if (!Number.isFinite(n)) return String(limit);
  const decimal = displayChoice().size === "decimal";
  const k = decimal ? 1000 : 1024;
  if (n >= k * k) return `${(n / (k * k)).toFixed(1)} MB/s`;
  if (n >= k) return `${Math.floor(n / k)} ${decimal ? "kB" : "KB"}/s`;
  return `${n} B/s`;
}

/** Where the limit comes from, for people */
export function describeSource(source, entry) {
  switch (source) {
    case "schedule":
      return `Schedule entry ${entry}`;
    case "pause":
      return "Paused from the Status page";
    case "slow":
      return "Slowed from the Status page";
    default:
      return "Default limit";
  }
}

/** Bytes per second as MB/s for an input: 5242880 → "5", 1572864 → "1.5" */
export function toMBs(bytes) {
  return String(Number((Number(bytes) / MIB).toFixed(2)));
}

/** MB/s typed by a person as bytes per second; null when it is not a positive number */
export function fromMBs(text) {
  const n = Number(String(text).trim().replace(",", "."));
  if (String(text).trim() === "" || !Number.isFinite(n) || n <= 0) return null;
  return Math.max(1, Math.round(n * MIB));
}

/** A schedule entry for people: "mon-fri 18:00–23:00 Paused" */
export function describeEntry(entry) {
  return `${entry.days} ${entry.start}–${entry.end} ${rate(entry.limit)}`;
}

/** A schedule entry as an editor row: `kind` is "unlimited", "paused" or "rate" */
export function rowFromEntry(entry) {
  const limit = entry.limit;
  const kind = limit === "unlimited" || limit === "paused" ? limit : "rate";
  const rate = kind === "rate";
  // `bytes` keeps the saved value: "1.23" MB/s shown for 1290000 must not save as 1289748
  return { days: entry.days, start: entry.start, end: entry.end, kind, mbs: rate ? toMBs(limit) : "", bytes: rate ? Number(limit) : null };
}

/**
 * An editor row as a schedule entry. A rate that is not a positive number is sent as
 * typed, so the save is refused with the entry and field named.
 */
export function entryFromRow(row) {
  const entry = { days: row.days.trim(), start: row.start.trim(), end: row.end.trim() };
  if (row.kind !== "rate") return { ...entry, limit: row.kind };
  // The rate was not edited: send the saved bytes, not the rounded MB/s shown
  if (Number.isFinite(row.bytes) && row.bytes > 0 && String(row.mbs).trim() === toMBs(row.bytes)) {
    return { ...entry, limit: row.bytes };
  }
  const bytes = fromMBs(row.mbs);
  return { ...entry, limit: bytes ?? String(row.mbs).trim() };
}

/** Swap item `i` with its neighbour `i + by` (-1 up, 1 down); out of range does nothing */
export function move(list, i, by) {
  const j = i + by;
  if (i < 0 || j < 0 || i >= list.length || j >= list.length) return list;
  const out = list.slice();
  [out[i], out[j]] = [out[j], out[i]];
  return out;
}
