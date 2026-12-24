// Higher contrast (Tasks/57): one more appearance choice, saved in this browser.
// theme.js is a classic script for <head>, so it runs here in a small fake page.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const SOURCE = readFileSync(new URL("../../ui/theme.js", import.meta.url), "utf8");
const CSS = readFileSync(new URL("../../ui/app.css", import.meta.url), "utf8");

/** Run theme.js with `saved` in storage, on a system that asks for more contrast or not */
function page(saved, system = false) {
  const attrs = new Map();
  const items = new Map(saved === undefined ? [] : [["putio-sync.appearance", saved]]);
  const query = { matches: system, listeners: [], addEventListener: (_, f) => query.listeners.push(f) };
  const window = {
    localStorage: { getItem: (k) => (items.has(k) ? items.get(k) : null), setItem: (k, v) => items.set(k, String(v)) },
    matchMedia: (q) => (assert.equal(q, "(prefers-contrast: more)"), query),
  };
  const document = {
    documentElement: { setAttribute: (k, v) => attrs.set(k, v), removeAttribute: (k) => attrs.delete(k) },
    dispatchEvent: () => {},
  };
  class CustomEvent {
    constructor(type, init) {
      this.type = type;
      this.detail = init.detail;
    }
  }
  vm.runInNewContext(SOURCE, { window, document, CustomEvent });
  /** The system setting changes while the page is open */
  const systemAsks = (more) => {
    query.matches = more;
    for (const f of query.listeners) f(query);
  };
  return { appearance: window.appearance, attrs, items, systemAsks };
}

test("the default follows the system, and without a system wish it is the UI as it was", () => {
  const { appearance, attrs } = page();
  assert.equal(appearance.get().contrast, "system");
  assert.deepEqual([...appearance.CONTRASTS], ["system", "standard", "more"]);
  assert.equal(attrs.has("data-contrast"), false);
});

test("a system that asks for more contrast gets it, also when it asks later", () => {
  const { attrs, systemAsks } = page(undefined, true);
  assert.equal(attrs.get("data-contrast"), "more");
  systemAsks(false);
  assert.equal(attrs.has("data-contrast"), false);
  systemAsks(true);
  assert.equal(attrs.get("data-contrast"), "more");
});

test("More is applied at once and saved; Standard wins over the system", () => {
  const { appearance, attrs, items, systemAsks } = page(undefined, true);
  appearance.set({ contrast: "standard" });
  assert.equal(attrs.has("data-contrast"), false);
  assert.equal(JSON.parse(items.get("putio-sync.appearance")).contrast, "standard");
  systemAsks(true);
  assert.equal(attrs.has("data-contrast"), false, "a system change does not undo the choice");
  appearance.set({ contrast: "more" });
  assert.equal(attrs.get("data-contrast"), "more");
  systemAsks(false);
  assert.equal(attrs.get("data-contrast"), "more");
});

test("a saved choice is on the page before anything else runs", () => {
  assert.equal(page(JSON.stringify({ contrast: "more" })).attrs.get("data-contrast"), "more");
  assert.equal(page(JSON.stringify({ contrast: "standard" }), true).attrs.has("data-contrast"), false);
});

test("a choice saved before this existed, or an unknown one, follows the system", () => {
  for (const saved of [JSON.stringify({ mode: "dark", text: "large" }), JSON.stringify({ contrast: "max" })]) {
    const { appearance, attrs } = page(saved);
    assert.equal(appearance.get().contrast, "system", saved);
    assert.equal(attrs.has("data-contrast"), false, saved);
  }
});

test("a browser without matchMedia still loads, with standard contrast", () => {
  const attrs = new Map();
  const window = { localStorage: { getItem: () => null, setItem: () => {} } };
  const document = { documentElement: { setAttribute: (k, v) => attrs.set(k, v), removeAttribute: (k) => attrs.delete(k) }, dispatchEvent: () => {} };
  vm.runInNewContext(SOURCE, { window, document, CustomEvent: class {} });
  assert.equal(window.appearance.get().contrast, "system");
  assert.equal(attrs.has("data-contrast"), false);
});

test("the choice keeps the others, and the other way round", () => {
  const { appearance } = page(JSON.stringify({ mode: "light", accent: "pink", text: "large" }));
  appearance.set({ contrast: "more" });
  appearance.set({ accent: "green" });
  assert.deepEqual({ ...appearance.get() }, { mode: "light", accent: "green", density: "comfortable", text: "large", motion: "system", contrast: "more" });
});

test("the stylesheet has a higher-contrast palette for the page and for every accent", () => {
  assert.match(CSS, /^\[data-contrast="more"\], \[data-contrast="more"\] \[data-accent\] \{ --bg: /m);
  for (const accent of ["blue", "indigo", "teal", "green", "orange", "pink", "graphite"]) {
    assert.ok(CSS.includes(`[data-contrast="more"][data-accent="${accent}"], [data-contrast="more"] [data-accent="${accent}"] { --accent: `), accent);
  }
  // it comes after the accent rules, which it has to override at the same weight
  assert.ok(CSS.indexOf('\n[data-contrast="more"], ') > CSS.lastIndexOf('\n[data-accent="graphite"]'));
});
