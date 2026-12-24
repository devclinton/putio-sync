// Display formatting for sizes, durations and times. Sizes, clock and date follow the
// per-browser choices in display.js; the defaults are the original output.

import { get as displayChoice } from "./display.js";

const DASH = "—";
const UNITS = ["B", "KB", "MB", "GB", "TB", "PB"];
const SI_UNITS = ["B", "kB", "MB", "GB", "TB", "PB"];

/** The URL when it is an https link, else null (update links come from release metadata). */
export function httpsUrl(url) {
  return typeof url === "string" && /^https:\/\/[^\s/]/i.test(url) ? url : null;
}

/** 1536 → "1.5 KB" (binary, 1024, the default); 1500 → "1.5 kB" when the choice is decimal (1000). One decimal. */
export function bytes(n) {
  if (n == null || !Number.isFinite(Number(n))) return DASH;
  const decimal = displayChoice().size === "decimal";
  const base = decimal ? 1000 : 1024;
  const units = decimal ? SI_UNITS : UNITS;
  let value = Number(n);
  let unit = 0;
  while (Math.abs(value) >= base && unit < units.length - 1) {
    value /= base;
    unit += 1;
  }
  // 999 950 would print as "1000.0 kB": a value that rounds up to a full unit moves up one
  if (unit > 0 && unit < units.length - 1 && Math.abs(Number(value.toFixed(1))) >= base) {
    value /= base;
    unit += 1;
  }
  return unit === 0 ? `${Math.round(value)} B` : `${value.toFixed(1)} ${units[unit]}`;
}

const pad = (n) => String(n).padStart(2, "0");

/** 45 → "45s", 185 → "3m 05s", 3720 → "1h 02m", 93600 → "1d 02h". */
export function duration(seconds) {
  if (seconds == null || !Number.isFinite(Number(seconds))) return DASH;
  const s = Math.max(0, Math.round(Number(seconds)));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m ${pad(s % 60)}s`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ${pad(Math.floor((s % 3600) / 60))}m`;
  return `${Math.floor(s / 86400)}d ${pad(Math.floor((s % 86400) / 3600))}h`;
}

/** An ISO time relative to now: "3 s ago", "in 42 s", "5 min ago", "2 h ago". */
export function relative(iso) {
  if (!iso) return DASH;
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return DASH;
  const diff = Math.round((t - Date.now()) / 1000);
  const abs = Math.abs(diff);
  let text;
  if (abs < 60) text = `${abs} s`;
  else if (abs < 3600) text = `${Math.round(abs / 60)} min`;
  else if (abs < 86400) text = `${Math.round(abs / 3600)} h`;
  else text = `${Math.round(abs / 86400)} d`;
  if (abs < 1) return "now";
  return diff < 0 ? `${text} ago` : `in ${text}`;
}

/** 50 → "50.0%". */
export function percent(x) {
  if (x == null || !Number.isFinite(Number(x))) return DASH;
  return `${Number(x).toFixed(1)}%`;
}

/** SQLite and Put.io times are UTC without a zone ("2026-10-25 10:00:00"): mark them UTC. */
export function utc(t) {
  if (!t || /[zZ]|[+-]\d\d:?\d\d$/.test(t)) return t;
  return `${t.replace(" ", "T")}Z`;
}

/** `Intl` options for the chosen clock: none for automatic. `auto` is what automatic means
 * where the view has its own default (the log's times are 24-hour). */
export function hourCycle(auto = {}) {
  const { clock } = displayChoice();
  return clock === "auto" ? auto : { hourCycle: clock === "12" ? "h12" : "h23" };
}

/** A Date's local day as "2026-12-23" when that is the chosen date format, else null: the
 * caller then keeps its own wording. */
export function isoDay(d) {
  return displayChoice().date === "iso" ? `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}` : null;
}

/** An ISO time as local date and time: the browser's format, or the chosen clock and date ("2026-12-23 15:05"). */
export function dateTime(iso) {
  if (!iso) return DASH;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return DASH;
  const cycle = hourCycle();
  const day = isoDay(d);
  if (!day) return d.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short", ...cycle });
  return `${day} ${d.toLocaleTimeString(undefined, { timeStyle: "short", ...cycle })}`;
}

/** Bytes per second: "1.2 MB/s". */
export function speed(bps) {
  if (bps == null || !Number.isFinite(Number(bps))) return DASH;
  return `${bytes(bps)}/s`;
}
