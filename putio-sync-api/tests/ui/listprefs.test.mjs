// Remembered sort order (Tasks/52): each list page keeps its last sort in this browser.

import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { recall, remember } from "../../ui/listprefs.js";

const KEYS = ["name", "size", "date"];

function storage() {
  const items = new Map();
  globalThis.localStorage = {
    getItem: (k) => (items.has(k) ? items.get(k) : null),
    setItem: (k, v) => items.set(k, String(v)),
    removeItem: (k) => items.delete(k),
  };
  return items;
}

afterEach(() => {
  delete globalThis.localStorage;
});

test("a sort is remembered per list and comes back", () => {
  storage();
  remember("files", { key: "size", desc: true });
  remember("transfers", { key: "name", desc: false });
  assert.deepEqual(recall("files", KEYS), { key: "size", desc: true });
  assert.deepEqual(recall("transfers", KEYS), { key: "name", desc: false });
  assert.equal(recall("putio", KEYS), null);
});

test("choosing the default order forgets the sort", () => {
  const items = storage();
  remember("files", { key: "size", desc: true });
  remember("files", null);
  assert.equal(recall("files", KEYS), null);
  assert.equal(items.size, 0);
});

test("a remembered column the list no longer has is ignored", () => {
  storage();
  remember("files", { key: "seeders", desc: true });
  assert.equal(recall("files", KEYS), null);
});

test("anything unexpected in storage is ignored", () => {
  const items = storage();
  for (const bad of ["", "nonsense", "{}", "size-sideways", "-desc"]) {
    items.set("putio-sync.sort.files", bad);
    assert.equal(recall("files", KEYS), null, bad);
  }
});

test("no storage, or storage that throws, changes nothing", () => {
  assert.equal(recall("files", KEYS), null);
  remember("files", { key: "size", desc: true });
  const blocked = () => {
    throw new Error("blocked");
  };
  globalThis.localStorage = { getItem: blocked, setItem: blocked, removeItem: blocked };
  remember("files", { key: "size", desc: true });
  remember("files", null);
  assert.equal(recall("files", KEYS), null);
});
