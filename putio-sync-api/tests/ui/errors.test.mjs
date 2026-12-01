// Feature 072: errors.js collects the web UI's usage and error reports and sends them to its
// own daemon. Loaded here as a classic script in a vm sandbox with a fake browser.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import vm from "node:vm";

const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "../../ui/errors.js"), "utf8");
const ORIGIN = "https://nas:8080";

function load({ token = null, fetchImpl = null, storageBroken = false } = {}) {
  const handlers = {};
  const calls = [];
  const sandbox = {
    __putioReportTesting: true,
    location: { origin: ORIGIN },
    document: { visibilityState: "visible", addEventListener: (t, f) => (handlers["doc:" + t] = f) },
    localStorage: {
      getItem: (k) => {
        if (storageBroken) throw new Error("blocked");
        return k === "putio-sync.token" ? token : null;
      },
    },
    setTimeout: () => 0,
    clearTimeout: () => {},
    addEventListener: (t, f) => (handlers[t] = f),
    fetch: async (url, init) => {
      calls.push({ url, init });
      if (fetchImpl) return fetchImpl(url, init);
      if (url === "/auth/status") return { ok: true, status: 200, json: async () => ({ user: { csrf: "c1" } }) };
      return { ok: true, status: 204 };
    },
    console,
    URL,
  };
  sandbox.window = sandbox;
  sandbox.globalThis = sandbox;
  vm.createContext(sandbox);
  vm.runInContext(src, sandbox);
  return { sb: sandbox, handlers, calls, t: sandbox.__putioReportTest };
}

const events = (calls) => calls.filter((c) => c.url === "/ui-events").map((c) => JSON.parse(c.init.body).events);

test("file_name_from_url_cases", () => {
  const { t } = load();
  assert.equal(t.fileName("https://nas:8080/assets/provider.js?v=3#x", ORIGIN), "provider.js");
  assert.equal(t.fileName("https://nas:8080/assets/settings/form.js", ORIGIN), "settings/form.js");
  assert.equal(t.fileName("https://evil:8080/assets/provider.js", ORIGIN), null);
  assert.equal(t.fileName("chrome-extension://abc/x.js", ORIGIN), null);
  assert.equal(t.fileName("https://nas:8080/assets/i18n/fr.json", ORIGIN), null);
  assert.equal(t.fileName("https://nas:8080/assets/i18n/x.js", ORIGIN), null);
  assert.equal(t.fileName("", ORIGIN), null);
  assert.equal(t.fileName(undefined, ORIGIN), null);
});

test("syntax_error_is_reported_as_load", async () => {
  const { handlers, calls, t } = load();
  handlers.error({ error: new SyntaxError("x"), filename: ORIGIN + "/assets/provider.js", lineno: 42, message: "x" });
  await t.flush();
  const sent = events(calls);
  assert.equal(sent.length, 1);
  assert.equal(sent[0].length, 1);
  assert.deepEqual(
    { ...sent[0][0], message: undefined },
    { type: "error", kind: "load", name: "SyntaxError", file: "provider.js", line: 42, message: undefined },
  );
});

test("script_load_failure_is_load", async () => {
  const { handlers, calls, t } = load();
  handlers.error({ target: { tagName: "SCRIPT", src: ORIGIN + "/assets/plugins.js" } });
  await t.flush();
  const e = events(calls)[0][0];
  assert.equal(e.kind, "load");
  assert.equal(e.file, "plugins.js");
  assert.equal(e.name, "Error");
});

test("other_errors_are_uncaught_and_rejections", async () => {
  const { handlers, calls, t } = load();
  handlers.error({ error: new TypeError("t"), filename: ORIGIN + "/assets/app.js", lineno: 3 });
  handlers.unhandledrejection({ reason: new RangeError("r") });
  await t.flush();
  const [a, b] = events(calls)[0];
  assert.equal(a.kind, "uncaught");
  assert.equal(a.name, "TypeError");
  assert.equal(b.kind, "rejection");
  assert.equal(b.name, "RangeError");
});

test("duplicates_are_dropped", async () => {
  const { handlers, calls, t } = load();
  const ev = { error: new TypeError("t"), filename: ORIGIN + "/assets/app.js", lineno: 3 };
  handlers.error(ev);
  handlers.error(ev);
  assert.equal(t.queue.length, 1);
  await t.flush();
  assert.equal(events(calls)[0].length, 1);
});

test("batches_at_ten", async () => {
  const { sb, calls } = load();
  for (let i = 0; i < 10; i++) sb.putioReport({ type: "feature", name: "palette_open" });
  await new Promise((r) => setImmediate(r));
  assert.equal(events(calls).length, 1);
  assert.equal(events(calls)[0].length, 10);
});

test("report_never_throws_when_fetch_and_storage_fail", async () => {
  const { sb, t } = load({ storageBroken: true, fetchImpl: async () => { throw new Error("down"); } });
  const rejected = [];
  const on = (e) => rejected.push(e);
  process.on("unhandledRejection", on);
  sb.putioReport({ type: "feature", name: "help_open" });
  sb.putioReport(null);
  await t.flush();
  await new Promise((r) => setImmediate(r));
  process.off("unhandledRejection", on);
  assert.deepEqual(rejected, []);
});

test("uses_bearer_token_when_stored", async () => {
  const { sb, calls, t } = load({ token: "t" });
  sb.putioReport({ type: "page", name: "status" });
  await t.flush();
  const call = calls.find((c) => c.url === "/ui-events");
  assert.equal(call.init.headers.Authorization, "Bearer t");
  assert.equal(call.init.keepalive, true);
  assert.equal(calls.some((c) => c.url === "/auth/status"), false);
});

test("csrf_token_fetched_once_without_bearer", async () => {
  const { sb, calls, t } = load();
  sb.putioReport({ type: "page", name: "status" });
  await t.flush();
  sb.putioReport({ type: "page", name: "queue" });
  await t.flush();
  assert.equal(calls.filter((c) => c.url === "/auth/status").length, 1);
  assert.equal(calls.find((c) => c.url === "/ui-events").init.headers["X-CSRF-Token"], "c1");
});

test("401_keeps_queue_other_failures_drop", async () => {
  let status = 401;
  const { sb, calls, t } = load({
    token: "t",
    fetchImpl: async () => ({ ok: false, status }),
  });
  sb.putioReport({ type: "page", name: "status" });
  await t.flush();
  assert.equal(t.queue.length, 1);
  status = 500;
  await t.flush();
  assert.equal(t.queue.length, 0);
  assert.equal(events(calls).length, 2);
});

test("csrf_missing_at_first_is_asked_again_and_kept_events_are_sent", async () => {
  let csrf = null;
  const posted = [];
  const { sb, calls, t } = load({
    fetchImpl: async (url, init) => {
      if (url === "/auth/status") return { ok: true, status: 200, json: async () => (csrf ? { user: { csrf } } : {}) };
      posted.push(init.headers["X-CSRF-Token"]);
      return { ok: false, status: csrf ? 204 : 401 };
    },
  });
  sb.putioReport({ type: "page", name: "status" });
  await t.flush();
  assert.equal(t.queue.length, 1);
  csrf = "new";
  await t.flush();
  assert.equal(calls.filter((c) => c.url === "/auth/status").length, 2);
  assert.equal(posted[posted.length - 1], "new");
  assert.equal(t.queue.length, 0);
});

test("403_clears_csrf_cache_and_keeps_batch", async () => {
  let token = "old";
  let status = 403;
  const { sb, calls, t } = load({
    fetchImpl: async (url) => {
      if (url === "/auth/status") return { ok: true, status: 200, json: async () => ({ user: { csrf: token } }) };
      return { ok: status < 300, status };
    },
  });
  sb.putioReport({ type: "page", name: "status" });
  await t.flush();
  assert.equal(t.queue.length, 1);
  token = "fresh";
  status = 204;
  await t.flush();
  assert.equal(calls.filter((c) => c.url === "/auth/status").length, 2);
  const last = calls.filter((c) => c.url === "/ui-events").pop();
  assert.equal(last.init.headers["X-CSRF-Token"], "fresh");
  assert.equal(t.queue.length, 0);
});

test("lazy_import_failure_reports_one_load_event", async () => {
  const { sb, t, calls } = load();
  assert.equal(typeof sb.putioReportLoad, "function");
  sb.putioReportLoad("pages/settings.js", new SyntaxError("Unexpected token"));
  sb.putioReportLoad("pages/settings.js", new SyntaxError("Unexpected token"));
  assert.equal(t.queue.length, 1);
  assert.deepEqual(
    { ...t.queue[0] },
    { type: "error", kind: "load", name: "SyntaxError", file: "pages/settings.js", line: 0, message: "Unexpected token" },
  );
  await t.flush();
  assert.equal(events(calls)[0].length, 1);
});

test("app_js_reports_rejected_lazy_imports_and_skips_page_view", () => {
  const app = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "../../ui/app.js"), "utf8");
  assert.match(app, /loadFailed\(lazyFile\(name\), e\)/);
  assert.match(app, /ok !== false && globalThis\.putioReport/);
});
