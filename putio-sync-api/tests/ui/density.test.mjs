// Density (Tasks/53): the appearance setting also holds comfortable or compact rows.
// theme.js is a classic script for <head>, so it runs here in a small fake page.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const SOURCE = readFileSync(new URL("../../ui/theme.js", import.meta.url), "utf8");
const CSS = readFileSync(new URL("../../ui/app.css", import.meta.url), "utf8");

/** Run theme.js with `saved` in storage; returns the page's pieces */
function page(saved) {
  const attrs = new Map();
  const items = new Map(saved === undefined ? [] : [["putio-sync.appearance", saved]]);
  const events = [];
  const window = {
    localStorage: { getItem: (k) => (items.has(k) ? items.get(k) : null), setItem: (k, v) => items.set(k, String(v)) },
  };
  const document = {
    documentElement: { setAttribute: (k, v) => attrs.set(k, v), removeAttribute: (k) => attrs.delete(k) },
    dispatchEvent: (e) => events.push(e),
  };
  class CustomEvent {
    constructor(type, init) {
      this.type = type;
      this.detail = init.detail;
    }
  }
  vm.runInNewContext(SOURCE, { window, document, CustomEvent });
  return { appearance: window.appearance, attrs, items, events };
}

test("comfortable is the default and puts nothing on the page", () => {
  const { appearance, attrs } = page();
  assert.equal(appearance.get().density, "comfortable");
  assert.deepEqual([...appearance.DENSITIES], ["comfortable", "compact"]);
  assert.equal(attrs.has("data-density"), false);
});

test("compact is applied at once, saved, and announced", () => {
  const { appearance, attrs, items, events } = page();
  appearance.set({ density: "compact" });
  assert.equal(attrs.get("data-density"), "compact");
  assert.equal(JSON.parse(items.get("putio-sync.appearance")).density, "compact");
  assert.equal(events.at(-1).type, "appearancechange");
  assert.equal(events.at(-1).detail.density, "compact");
  appearance.set({ density: "comfortable" });
  assert.equal(attrs.has("data-density"), false);
});

test("a saved compact choice is on the page before anything else runs", () => {
  const { appearance, attrs } = page(JSON.stringify({ mode: "dark", accent: "teal", density: "compact" }));
  assert.equal(attrs.get("data-density"), "compact");
  assert.deepEqual({ ...appearance.get() }, { mode: "dark", accent: "teal", density: "compact", text: "default", motion: "system", contrast: "system" });
});

test("a choice saved before density existed, or an unknown one, is comfortable", () => {
  for (const saved of [JSON.stringify({ mode: "dark", accent: "teal" }), JSON.stringify({ density: "tiny" }), "nonsense"]) {
    const { appearance, attrs } = page(saved);
    assert.equal(appearance.get().density, "comfortable", saved);
    assert.equal(attrs.has("data-density"), false, saved);
  }
});

test("changing the density keeps the mode and accent, and the other way round", () => {
  const { appearance } = page(JSON.stringify({ mode: "light", accent: "pink" }));
  appearance.set({ density: "compact" });
  assert.deepEqual({ ...appearance.get() }, { mode: "light", accent: "pink", density: "compact", text: "default", motion: "system", contrast: "system" });
  appearance.set({ accent: "green" });
  assert.equal(appearance.get().density, "compact");
});

test("the stylesheet tightens list tables for compact, but not on phones or in form tables", () => {
  const block = /@media \(min-width: 601px\) \{\n((?:  .*\n)+)\}/g;
  const compact = [...CSS.matchAll(block)].map((m) => m[1]).filter((body) => body.includes('[data-density="compact"]'));
  assert.equal(compact.length, 1, "one block, for screens wider than a phone");
  assert.match(compact[0], /\[data-density="compact"\] \.table:not\(\.override-table\) td \{ padding: \d+px \d+px; \}/);
  // nothing outside that block, and nothing that reaches the form tables
  const outside = CSS.replace(compact[0], "");
  assert.equal(outside.includes('[data-density="compact"]'), false);
  for (const line of compact[0].split("\n").filter((l) => /\b(th|td)\b/.test(l))) assert.match(line, /:not\(\.override-table\)/);
});
