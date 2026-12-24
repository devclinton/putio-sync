// Remembered sort order (Tasks/52): each list page keeps its last sort in this browser.

import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import { recall, recallHidden, remember, rememberHidden } from "../../ui/listprefs.js";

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

// ---- Hidden columns (Tasks/54) ------------------------------------------------

const OPTIONAL = ["kind", "size", "modified"];

test("hidden columns are remembered per list and come back", () => {
  storage();
  rememberHidden("files", ["kind", "modified"]);
  rememberHidden("transfers", ["speed"]);
  assert.deepEqual(recallHidden("files", OPTIONAL), ["kind", "modified"]);
  assert.deepEqual(recallHidden("transfers", ["status", "speed"]), ["speed"]);
  assert.deepEqual(recallHidden("putio", OPTIONAL), []);
});

test("showing every column again forgets the choice", () => {
  const items = storage();
  rememberHidden("files", ["kind"]);
  rememberHidden("files", []);
  assert.deepEqual(recallHidden("files", OPTIONAL), []);
  assert.equal(items.size, 0);
});

test("only columns the list lets a person hide are hidden", () => {
  storage();
  rememberHidden("files", ["name", "actions", "size", "seeders", "size"]);
  assert.deepEqual(recallHidden("files", OPTIONAL), ["size"]);
});

test("junk where the hidden columns are kept hides nothing", () => {
  const items = storage();
  for (const bad of ["", "nonsense", "{}", '"size"', "[1,null]", '{"0":"size"}']) {
    items.set("putio-sync.columns.files", bad);
    assert.deepEqual(recallHidden("files", OPTIONAL), [], bad);
  }
});

test("hidden columns without storage, or with storage that throws, hide nothing", () => {
  assert.deepEqual(recallHidden("files", OPTIONAL), []);
  rememberHidden("files", ["size"]);
  const blocked = () => {
    throw new Error("blocked");
  };
  globalThis.localStorage = { getItem: blocked, setItem: blocked, removeItem: blocked };
  rememberHidden("files", ["size"]);
  assert.deepEqual(recallHidden("files", OPTIONAL), []);
});

test("the sort and the hidden columns of a list do not touch each other", () => {
  storage();
  remember("files", { key: "size", desc: true });
  rememberHidden("files", ["size"]);
  rememberHidden("files", []);
  assert.deepEqual(recall("files", KEYS), { key: "size", desc: true });
});
