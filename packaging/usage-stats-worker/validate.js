// Validates one usage stats payload (schema 1 or 2) against an allow-list, and turns it into the
// counts the worker keeps. Plain JS with no Worker APIs, so `node --test` can run it.
// Anything not on the lists is rejected, never stored.

export const SCHEMA = 2;
/** Schemas accepted; 1 has no `ui` key */
export const SCHEMAS = [1, 2];
/** Largest body accepted, in bytes */
export const MAX_BODY = 4096;

const BUILDS = ["snap", "flatpak", "unraid", "truenas", "casaos", "umbrel", "container", "homebrew", "deb", "winget", "pkg", "setup", "archive", "unknown"];
const OSES = ["linux", "macos", "windows", "freebsd", "netbsd", "openbsd", "other"];
const ARCHES = ["x86_64", "aarch64", "arm", "x86", "riscv64", "powerpc64", "s390x", "other"];
const PLUGINS = ["discord", "emby", "jellyfin", "ntfy", "plex", "pushover", "telegram"];
const FILES = ["0", "1-10", "11-100", "101-1000", "1000+"];
const LIBRARY = ["<100GB", "100GB-1TB", "1-10TB", "10TB+"];
const FLAGS = ["arr", "watch_folders", "event_hooks", "dlna", "tailscale", "metrics", "subtitles", "crash_reports"];
const STAGES = ["pre_download", "pre_processing", "post_processing"];
const TOP = ["schema", "install_id", "version", "build", "os", "arch", "features", "sizes"];

// keep in step with putio-sync-core/src/ui_events.rs
const PAGES = ["status", "active", "queue", "putio", "files", "transfers", "search", "history", "stats", "doctor", "library", "logs", "settings", "update", "news"];
const SECTIONS = ["general", "notifications", "putio", "downloads", "rules", "integrations", "plugins", "media-server", "network", "sign-in", "advanced"];
const UI_FEATURES = ["palette_open", "tour_start", "tour_finish", "help_open", "guide_open", "pick_files", "release_search", "organise_run", "workbench_open", "provider_switch", "manual_sync", "clear_completed", "update_check", "crash_report_view"];
const ERROR_KINDS = ["load", "uncaught", "rejection", "api"];
const ERROR_NAMES = ["SyntaxError", "TypeError", "ReferenceError", "RangeError", "Error", "other"];
const ROUTE_GROUPS = ["active", "arr", "bandwidth", "crash-reports", "doctor", "events", "history", "hooks", "library", "listen", "local", "logs", "media-server", "organise", "plugins", "putio", "releases", "rules", "search", "settings", "stats", "status", "tailscale", "ui-events", "update", "usage-stats", "verify", "whats-new", "other"];
const USAGE_BUCKETS = ["0", "1-5", "6+"];
const ERROR_BUCKETS = ["1", "2-10", "11+"];
/** Most error signatures in one payload */
const MAX_ERRORS = 20;
/** A shipped script, at most one directory deep (`pages/status.js`), or `other` */
const ERROR_FILE = /^(([a-z0-9_]+\/)?[a-z0-9_]+\.js|other)$/;

const UUID4 = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
const VERSION = /^\d{1,3}\.\d{1,3}\.\d{1,3}(-[0-9A-Za-z]([0-9A-Za-z.]{0,14}[0-9A-Za-z])?)?$/;
/** Most distinct values kept per field in one day's record; the rest count as `field:other` */
export const MAX_VALUES = 200;

const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
const sameKeys = (obj, keys) => Object.keys(obj).length === keys.length && keys.every((k) => k in obj);

/**
 * `{ ok: true, id, counts }` for a valid payload, `{ ok: false, error }` otherwise.
 * `counts` is a list of `[field, value]` pairs to add one to; `id` is the install id, used only
 * to count an install once a day.
 */
export function validate(p) {
  const bad = (error) => ({ ok: false, error });
  if (!isObject(p)) return bad("not an object");
  if (!SCHEMAS.includes(p.schema)) return bad("unsupported schema");
  if (!sameKeys(p, p.schema === 1 ? TOP : [...TOP, "ui"])) return bad("unexpected or missing keys");
  if (typeof p.install_id !== "string" || !UUID4.test(p.install_id)) return bad("install_id");
  if (typeof p.version !== "string" || !VERSION.test(p.version)) return bad("version");
  if (!BUILDS.includes(p.build)) return bad("build");
  if (!OSES.includes(p.os)) return bad("os");
  if (!ARCHES.includes(p.arch)) return bad("arch");

  const f = p.features;
  if (!isObject(f) || !sameKeys(f, [...FLAGS, "pipeline_stages", "plugins"])) return bad("features");
  if (!FLAGS.every((k) => typeof f[k] === "boolean")) return bad("features");
  const s = f.pipeline_stages;
  if (!isObject(s) || !sameKeys(s, STAGES) || !STAGES.every((k) => typeof s[k] === "boolean")) return bad("pipeline_stages");
  if (!Array.isArray(f.plugins) || f.plugins.length > PLUGINS.length || new Set(f.plugins).size !== f.plugins.length || !f.plugins.every((n) => PLUGINS.includes(n))) return bad("plugins");

  const z = p.sizes;
  if (!isObject(z) || !sameKeys(z, ["files_per_day", "library"])) return bad("sizes");
  if (!FILES.includes(z.files_per_day) || !LIBRARY.includes(z.library)) return bad("sizes");

  let uiCounts = [];
  if (p.schema === 2) {
    uiCounts = checkUi(p.ui);
    if (!uiCounts) return bad("ui");
  }

  const counts = [
    ["installs", "all"],
    ["version", p.version],
    ["build", p.build],
    ["os", p.os],
    ["arch", p.arch],
    ["files_per_day", z.files_per_day],
    ["library", z.library],
    ...FLAGS.filter((k) => f[k]).map((k) => ["feature", k]),
    ...STAGES.filter((k) => s[k]).map((k) => ["stage", k]),
    ...f.plugins.map((n) => ["plugin", n]),
    ...uiCounts,
  ];
  return { ok: true, id: p.install_id, counts };
}

/** One `{ name: bucket }` map: every listed name, each with a usage bucket. Counts for non-zero buckets, or null. */
function checkUsage(map, list, field) {
  if (!isObject(map) || !sameKeys(map, list)) return null;
  const out = [];
  for (const name of list) {
    if (!USAGE_BUCKETS.includes(map[name])) return null;
    if (map[name] !== "0") out.push([field, `${name}:${map[name]}`]);
  }
  return out;
}

/** The `ui` object of a schema 2 payload: the counts it adds, or null when anything is off */
function checkUi(ui) {
  if (!isObject(ui) || !sameKeys(ui, ["pages", "sections", "features", "errors"])) return null;
  const pages = checkUsage(ui.pages, PAGES, "page");
  const sections = checkUsage(ui.sections, SECTIONS, "section");
  const features = checkUsage(ui.features, UI_FEATURES, "feature");
  if (!pages || !sections || !features) return null;
  if (!Array.isArray(ui.errors) || ui.errors.length > MAX_ERRORS) return null;
  const errors = [];
  for (const e of ui.errors) {
    if (!isObject(e) || !sameKeys(e, ["kind", "name", "file", "line", "count"])) return null;
    if (!ERROR_KINDS.includes(e.kind)) return null;
    if (!(e.kind === "api" ? ROUTE_GROUPS : ERROR_NAMES).includes(e.name)) return null;
    if (typeof e.file !== "string" || !ERROR_FILE.test(e.file)) return null;
    if (!Number.isInteger(e.line) || e.line < 0 || e.line > 1000000) return null;
    if (!ERROR_BUCKETS.includes(e.count)) return null;
    errors.push(["error", `${e.kind}:${e.name}:${e.file}:${e.line}`]);
  }
  return [...pages, ...sections, ...features, ...errors];
}

/**
 * Add one to each `[field, value]` in a day's tally (`{ "field:value": n }`). At most `cap`
 * distinct values are kept per field; a new value past that is folded into `field:other`, so a
 * flood of made-up values cannot grow the record without bound.
 */
export function tally(day, counts, cap = MAX_VALUES) {
  const out = { ...day };
  const distinct = {};
  for (const key of Object.keys(out)) {
    const field = key.slice(0, key.indexOf(":"));
    distinct[field] = (distinct[field] || 0) + 1;
  }
  for (const [field, value] of counts) {
    let key = `${field}:${value}`;
    if (!(key in out)) {
      if ((distinct[field] || 0) >= cap) key = `${field}:other`;
      if (!(key in out)) distinct[field] = (distinct[field] || 0) + 1;
    }
    out[key] = (out[key] || 0) + 1;
  }
  return out;
}

/**
 * Read a request body as text, counting bytes, and stop as soon as it passes `limit`.
 * Returns the text, or `null` when the body is too large.
 */
export async function readLimited(request, limit = MAX_BODY) {
  if (!request.body) return "";
  const reader = request.body.getReader();
  const chunks = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > limit) {
      await reader.cancel().catch(() => {});
      return null;
    }
    chunks.push(value);
  }
  const all = new Uint8Array(size);
  let at = 0;
  for (const c of chunks) {
    all.set(c, at);
    at += c.byteLength;
  }
  return new TextDecoder().decode(all);
}
