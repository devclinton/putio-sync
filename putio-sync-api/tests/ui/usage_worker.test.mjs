// Feature 058: the usage stats receiver's validator (packaging/usage-stats-worker/validate.js).
// Run with `node --test`; tests/ui_js.rs runs it in cargo test.

import assert from "node:assert/strict";
import { test } from "node:test";
import { MAX_BODY, MAX_VALUES, readLimited, tally, validate } from "../../../packaging/usage-stats-worker/validate.js";
import worker from "../../../packaging/usage-stats-worker/worker.js";

const kv = () => {
  const m = new Map();
  return { get: async (k, t) => (m.has(k) ? (t === "json" ? JSON.parse(m.get(k)) : m.get(k)) : null), put: async (k, v) => void m.set(k, v), m };
};
const post = (body, headers = {}) => new Request("https://x/", { method: "POST", headers: { "content-type": "application/json", "content-length": String(new TextEncoder().encode(body).length), ...headers }, body });
const streamOf = (bytes) => new ReadableStream({ start(c) { c.enqueue(bytes); c.close(); } });

const good2 = () => {
  const p = good();
  const m = (list) => Object.fromEntries(list.map((n) => [n, "0"]));
  p.schema = 2;
  p.ui = {
    pages: m(["status", "active", "queue", "putio", "files", "transfers", "search", "history", "stats", "doctor", "library", "logs", "settings", "update", "news"]),
    sections: m(["general", "notifications", "putio", "downloads", "rules", "integrations", "plugins", "media-server", "network", "sign-in", "advanced"]),
    features: m(["palette_open", "tour_start", "tour_finish", "help_open", "guide_open", "pick_files", "release_search", "organise_run", "workbench_open", "provider_switch", "manual_sync", "clear_completed", "update_check", "crash_report_view"]),
    errors: [],
  };
  p.ui.pages.settings = "1-5";
  p.ui.errors = [{ kind: "uncaught", name: "TypeError", file: "pages/status.js", line: 42, count: "2-10" }];
  return p;
};

const good = () => ({
  schema: 1,
  install_id: "11111111-2222-4333-8444-555555555555",
  version: "0.9.1",
  build: "container",
  os: "linux",
  arch: "x86_64",
  features: {
    arr: true,
    watch_folders: false,
    pipeline_stages: { pre_download: false, pre_processing: true, post_processing: false },
    event_hooks: false,
    plugins: ["ntfy", "plex"],
    dlna: false,
    tailscale: false,
    metrics: true,
    subtitles: false,
    crash_reports: false,
  },
  sizes: { files_per_day: "1-10", library: "100GB-1TB" },
});

test("a valid payload gives counts and no free text", () => {
  const r = validate(good());
  assert.equal(r.ok, true);
  const keys = r.counts.map(([f, v]) => `${f}:${v}`);
  for (const k of ["installs:all", "version:0.9.1", "build:container", "os:linux", "feature:arr", "feature:metrics", "stage:pre_processing", "plugin:ntfy", "plugin:plex", "library:100GB-1TB"]) {
    assert.ok(keys.includes(k), k);
  }
  assert.ok(!keys.includes("feature:dlna"));
});

test("anything off the allow-list is refused", () => {
  const cases = {
    "extra top key": (p) => (p.ip = "1.2.3.4"),
    "missing key": (p) => delete p.sizes,
    "other schema": (p) => (p.schema = 3),
    "ui on schema 1": (p) => (p.ui = good2().ui),
    "bad id": (p) => (p.install_id = "bobs-nas"),
    "id not v4": (p) => (p.install_id = "11111111-2222-1333-8444-555555555555"),
    "bad version": (p) => (p.version = "1.2.3; drop"),
    "bad build": (p) => (p.build = "bobs-box"),
    "bad os": (p) => (p.os = "BobOS"),
    "bad arch": (p) => (p.arch = "z80"),
    "user plugin": (p) => p.features.plugins.push("bobs-private-plugin"),
    "duplicate plugin": (p) => (p.features.plugins = ["ntfy", "ntfy"]),
    "flag not a boolean": (p) => (p.features.arr = "yes"),
    "extra feature": (p) => (p.features.hostname = true),
    "extra stage": (p) => (p.features.pipeline_stages.other = true),
    "bad bucket": (p) => (p.sizes.library = "12.5 TB"),
    "extra size": (p) => (p.sizes.exact_bytes = "1"),
  };
  for (const [name, change] of Object.entries(cases)) {
    const p = good();
    change(p);
    assert.equal(validate(p).ok, false, name);
  }
  for (const v of [null, [], "x", 1]) assert.equal(validate(v).ok, false);
});

test("a tally adds one to each count", () => {
  const once = tally({}, [["os", "linux"], ["installs", "all"]]);
  const twice = tally(once, [["os", "linux"]]);
  assert.deepEqual(twice, { "os:linux": 2, "installs:all": 1 });
  assert.deepEqual(once, { "os:linux": 1, "installs:all": 1 });
  assert.equal(MAX_BODY, 4096);
});

test("an oversized body is refused with and without Content-Length", async () => {
  const env = { STATS: kv() };
  const big = JSON.stringify({ pad: "a".repeat(MAX_BODY) });
  let res = await worker.fetch(post(big), env);
  assert.equal(res.status, 413);
  const stream = new Request("https://x/", { method: "POST", headers: { "content-type": "application/json" }, body: streamOf(new TextEncoder().encode(big)), duplex: "half" });
  assert.equal(stream.headers.get("content-length"), null);
  res = await worker.fetch(stream, env);
  assert.equal(res.status, 411);
  // a lying Content-Length is caught by the byte-limited reader
  res = await worker.fetch(post(big, { "content-length": "10" }), env);
  assert.equal(res.status, 413);
  assert.equal(await readLimited(new Request("https://x/", { method: "POST", body: big })), null);
  assert.equal(env.STATS.m.size, 0);
});

test("the limit counts bytes, not characters", async () => {
  const bytes = (n) => new TextEncoder().encode("é".repeat(n / 2));
  const mk = (b) => new Request("https://x/", { method: "POST", body: streamOf(b), duplex: "half" });
  assert.equal((await readLimited(mk(bytes(MAX_BODY)))).length, MAX_BODY / 2);
  assert.equal(await readLimited(mk(bytes(MAX_BODY + 2))), null);
  // 3000 characters is under 4096 as text but 6000 bytes
  const text = "é".repeat(3000);
  assert.ok(text.length < MAX_BODY);
  assert.equal((await worker.fetch(post(text), { STATS: kv() })).status, 413);
});

test("new versions past the cap fold into other", () => {
  const counts = (i) => [["version", `1.0.${i}`], ["os", "linux"]];
  let day = {};
  for (let i = 0; i < MAX_VALUES + 50; i++) day = tally(day, counts(i));
  const versions = Object.keys(day).filter((k) => k.startsWith("version:"));
  assert.equal(versions.length, MAX_VALUES + 1);
  assert.equal(day["version:other"], 50);
  assert.equal(day["os:linux"], MAX_VALUES + 50);
  day = tally(day, counts(0));
  assert.equal(day["version:1.0.0"], 2);
  assert.equal(validate({ ...good(), version: "1.2.3-rc.1" }).ok, true);
  assert.equal(validate({ ...good(), version: "1.2.3-" + "a".repeat(30) }).ok, false);
});

test("/summary is 404 unless PUBLIC_SUMMARY=1", async () => {
  const get = () => new Request("https://x/summary");
  assert.equal((await worker.fetch(get(), { STATS: kv() })).status, 404);
  assert.equal((await worker.fetch(get(), { STATS: kv(), PUBLIC_SUMMARY: "0" })).status, 404);
  assert.equal((await worker.fetch(get(), { STATS: kv(), PUBLIC_SUMMARY: "1" })).status, 200);
});

test("schema 2: a valid payload counts pages and errors", () => {
  const r = validate(good2());
  assert.equal(r.ok, true);
  const keys = r.counts.map(([f, v]) => `${f}:${v}`);
  assert.ok(keys.includes("page:settings:1-5"));
  assert.ok(keys.includes("error:uncaught:TypeError:pages/status.js:42"));
  assert.ok(!keys.some((k) => k.startsWith("page:status")));
});

test("schema 1 still passes and has no ui counts", () => {
  const r = validate(good());
  assert.equal(r.ok, true);
  assert.ok(!r.counts.some(([f]) => f === "page"));
});

test("schema 2 without ui, or with a bad ui, is refused", () => {
  const noUi = good2();
  delete noUi.ui;
  assert.equal(validate(noUi).ok, false);
  const file = (f) => {
    const p = good2();
    p.ui.errors[0].file = f;
    return validate(p);
  };
  assert.deepEqual(file("../x"), { ok: false, error: "ui" });
  assert.equal(file("pages/status.js").ok, true);
  assert.equal(file("settings/form.js").ok, true);
  assert.equal(file("other").ok, true);
  assert.equal(file("a/b/c.js").ok, false);
  assert.equal(file("/pages/status.js").ok, false);
  assert.equal(file("Status.js").ok, false);
  const mut = {
    "missing page": (p) => delete p.ui.pages.news,
    "unknown page": (p) => (p.ui.pages.evil = "0"),
    "bad bucket": (p) => (p.ui.pages.status = "7"),
    "bad kind": (p) => (p.ui.errors[0].kind = "x"),
    "bad name": (p) => (p.ui.errors[0].name = "Secret"),
    "api needs a route group": (p) => ((p.ui.errors[0].kind = "api"), (p.ui.errors[0].name = "TypeError")),
    "negative line": (p) => (p.ui.errors[0].line = -1),
    "huge line": (p) => (p.ui.errors[0].line = 1000001),
    "float line": (p) => (p.ui.errors[0].line = 1.5),
    "bad count": (p) => (p.ui.errors[0].count = "5"),
    "message key": (p) => (p.ui.errors[0].message = "x"),
    "21 errors": (p) => (p.ui.errors = Array.from({ length: 21 }, () => p.ui.errors[0])),
  };
  for (const [name, f] of Object.entries(mut)) {
    const p = good2();
    f(p);
    assert.deepEqual(validate(p), { ok: false, error: "ui" }, name);
  }
});

test("schema 2 api errors take a route group", () => {
  const p = good2();
  p.ui.errors = [{ kind: "api", name: "settings", file: "api.js", line: 500, count: "1" }];
  assert.equal(validate(p).ok, true);
});

test("the largest valid schema 2 payload fits in the body limit", () => {
  const p = good2();
  for (const sec of ["pages", "sections", "features"]) for (const k of Object.keys(p.ui[sec])) p.ui[sec][k] = "1-5";
  p.ui.errors = Array.from({ length: 20 }, () => ({ kind: "rejection", name: "ReferenceError", file: "settings/form.js", line: 1000000, count: "2-10" }));
  p.build = "container";
  p.features.plugins = ["discord", "emby", "jellyfin", "ntfy", "plex", "pushover", "telegram"];
  p.version = "123.123.123-rc.1234567890";
  assert.equal(validate(p).ok, true);
  assert.ok(new TextEncoder().encode(JSON.stringify(p)).length <= MAX_BODY);
});
