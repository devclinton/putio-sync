// What the provider can do, and the controls switched off for what it can't
// (ui/provider.js, feature 069). Run with `node --test`.

import assert from "node:assert/strict";
import { test } from "node:test";
import { NOT_AVAILABLE, gate, has, onProvider, providerLabel, providerOf, providersOf, several, standing, usageLines } from "../../ui/provider.js";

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

// Feature 071: several providers side by side
const RD = { name: "real-debrid", label: "Real-Debrid", capabilities: { folders: false, retry_transfer: false } };

test("the providers /status lists, and an older server's one provider", () => {
  assert.deepEqual(providersOf({ provider: PUTIO, providers: [PUTIO, RD] }), [PUTIO, RD]);
  assert.deepEqual(providersOf({ provider: PUTIO }), [PUTIO]);
  assert.deepEqual(providersOf(null), []);
  assert.equal(several([PUTIO]), false);
  assert.equal(several([PUTIO, RD]), true);
});

test("a row is on the provider it names, else the default one", () => {
  const all = [PUTIO, RD];
  assert.equal(providerOf(all, { provider: "real-debrid" }, PUTIO), RD);
  assert.equal(providerOf(all, {}, PUTIO), PUTIO);
  assert.equal(has(providerOf(all, { provider: "real-debrid" }, PUTIO), "retry_transfer"), false);
  assert.equal(providerLabel(all, { provider: "real-debrid" }), "Real-Debrid");
  assert.equal(providerLabel(all, { provider: "fake" }), "fake");
  assert.equal(providerLabel(all, { name: "a.mkv" }), null, "one provider: rows name none, so no badge");
  const rows = [{ id: 1, provider: "putio" }, { id: 2, provider: "real-debrid" }];
  assert.deepEqual(onProvider(rows, "real-debrid").map((r) => r.id), [2]);
  assert.deepEqual(onProvider(rows, ""), rows);
});

test("where a provider stands", () => {
  assert.equal(standing({ signed_in: false }), "Not signed in");
  assert.equal(standing({ signed_in: true, default: true, in_use: true }), "Default provider");
  assert.equal(standing({ signed_in: true, in_use: true, renewed: true }), "In use · token renewed automatically");
  assert.equal(standing({ signed_in: true, in_use: false }), "Signed in · restart putio-sync to use it");
  assert.equal(standing({ signed_in: true, switched_off: true }), "Signed in, switched off");
  assert.equal(standing({ signed_in: true, default: true, in_use: false, renewed: true }), "Default provider · restart to use it · token renewed automatically");
});

test("usage: a quota, or what a provider without one limits", () => {
  const gib = 1024 ** 3;
  assert.deepEqual(usageLines({ quota: { size: 100 * gib, used: 25 * gib, free: 75 * gib } }), ["25.0 GB of 100.0 GB used, 75.0 GB free"]);
  assert.deepEqual(usageLines({ quota: null, active_transfers: 3, transfer_limit: 25, premium_days: 1 }), ["No storage quota", "3 of 25 torrents running", "Premium: 1 day left"]);
  assert.deepEqual(usageLines({ active_transfers: 1, premium_days: 0 }), ["No storage quota", "1 torrent running", "No premium time left"]);
  assert.deepEqual(usageLines(null), []);
});
