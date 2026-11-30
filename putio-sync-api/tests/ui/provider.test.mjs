// What the provider can do, and the controls switched off for what it can't
// (ui/provider.js, feature 069). Run with `node --test`.

import assert from "node:assert/strict";
import { test } from "node:test";
import { NOT_AVAILABLE, gate, has } from "../../ui/provider.js";

const PUTIO = { name: "putio", label: "Put.io", capabilities: { folders: true, upload: true, retry_transfer: true } };
const OTHER = { name: "other", label: "Other", capabilities: { folders: false, upload: false, search: true } };

test("Put.io, and a server that names no provider, have every feature", () => {
  assert.equal(has(PUTIO, "folders"), true);
  assert.equal(has(null, "folders"), true);
  assert.equal(has(undefined, "upload"), true);
  assert.equal(has({ name: "putio" }, "upload"), true);
});

test("a provider says what it lacks", () => {
  assert.equal(has(OTHER, "folders"), false);
  assert.equal(has(OTHER, "search"), true);
});

test("a control for a missing feature is switched off with the reason", () => {
  const button = { disabled: false, title: "Remove empty folders" };
  const input = { disabled: false, title: "" };
  assert.equal(gate(OTHER, "folders", button, null, input), false);
  assert.deepEqual(button, { disabled: true, title: NOT_AVAILABLE });
  assert.deepEqual(input, { disabled: true, title: NOT_AVAILABLE });
});

test("on Put.io nothing is switched off", () => {
  const button = { disabled: false, title: "Remove empty folders" };
  assert.equal(gate(PUTIO, "folders", button), true);
  assert.equal(gate(null, "retry_transfer", button), true);
  assert.deepEqual(button, { disabled: false, title: "Remove empty folders" });
});
