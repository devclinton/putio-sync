// Text size and motion (Tasks/55): two more appearance choices, saved in this browser.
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
  const window = {
    localStorage: { getItem: (k) => (items.has(k) ? items.get(k) : null), setItem: (k, v) => items.set(k, String(v)) },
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
  return { appearance: window.appearance, attrs, items };
}

test("the defaults are the UI as it was: nothing on the page", () => {
  const { appearance, attrs } = page();
  assert.equal(appearance.get().text, "default");
  assert.equal(appearance.get().motion, "system");
  assert.deepEqual([...appearance.TEXT_SIZES], ["default", "large", "larger"]);
  assert.deepEqual([...appearance.MOTIONS], ["system", "reduced"]);
  assert.equal(attrs.has("data-text"), false);
  assert.equal(attrs.has("data-motion"), false);
});

test("a larger text size and reduced motion are applied at once and saved", () => {
  const { appearance, attrs, items } = page();
  appearance.set({ text: "larger", motion: "reduced" });
  assert.equal(attrs.get("data-text"), "larger");
  assert.equal(attrs.get("data-motion"), "reduced");
  const saved = JSON.parse(items.get("putio-sync.appearance"));
  assert.equal(saved.text, "larger");
  assert.equal(saved.motion, "reduced");
  appearance.set({ text: "default", motion: "system" });
  assert.equal(attrs.has("data-text"), false);
  assert.equal(attrs.has("data-motion"), false);
});

test("saved choices are on the page before anything else runs", () => {
  const { attrs } = page(JSON.stringify({ text: "large", motion: "reduced" }));
  assert.equal(attrs.get("data-text"), "large");
  assert.equal(attrs.get("data-motion"), "reduced");
});

test("a choice saved before these existed, or an unknown one, is the default", () => {
  for (const saved of [JSON.stringify({ mode: "dark", density: "compact" }), JSON.stringify({ text: "huge", motion: "none" })]) {
    const { appearance, attrs } = page(saved);
    assert.equal(appearance.get().text, "default", saved);
    assert.equal(appearance.get().motion, "system", saved);
    assert.equal(attrs.has("data-text"), false, saved);
    assert.equal(attrs.has("data-motion"), false, saved);
  }
});

test("the new choices keep the others, and the other way round", () => {
  const { appearance } = page(JSON.stringify({ mode: "light", accent: "pink", density: "compact" }));
  appearance.set({ text: "large" });
  appearance.set({ accent: "green" });
  assert.deepEqual({ ...appearance.get() }, { mode: "light", accent: "green", density: "compact", text: "large", motion: "system", contrast: "system" });
});

test("the stylesheet scales text from the root and stops motion", () => {
  assert.match(CSS, /^\[data-text="large"\] \{ font-size: 112\.5%; \}$/m);
  assert.match(CSS, /^\[data-text="larger"\] \{ font-size: 125%; \}$/m);
  assert.match(CSS, /^html\[data-motion="reduced"\] \*, html\[data-motion="reduced"\] \*::before, html\[data-motion="reduced"\] \*::after \{ animation: none !important; transition: none !important; scroll-behavior: auto !important; \}$/m);
  // the bars that hold text grow with it, and are the same as before at the default size
  assert.match(CSS, /--side: max\(224px, 14rem\);/);
  assert.match(CSS, /--tabbar: max\(60px, 3\.75rem\);/);
});
