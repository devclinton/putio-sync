// Feature 073 (T037): the Status headline, and its ranking, while the download folder guard holds the queue.
// Run with `node --test`; tests/ui_js.rs runs it in cargo test.

import assert from "node:assert/strict";
import { test } from "node:test";
import { confirmError, folderHeadline, needsFolderConfirm } from "../../ui/download_folder.js";

const ok = { database: "ok", putio: "ok" };
const status = (download_folder, reachability = ok) => ({ reachability, download_folder });

test("an available folder, or an older daemon, adds no headline", () => {
  assert.equal(folderHeadline(undefined), null);
  assert.equal(folderHeadline(status(undefined)), null);
  assert.equal(folderHeadline(status({ state: "available", path: "/downloads" })), null);
});

test("it ranks below Database unavailable and above every other headline", () => {
  const held = { state: "held", reason: "missing", path: "/downloads" };
  assert.equal(folderHeadline(status(held, { database: "unavailable", putio: "ok" })), null);
  assert.equal(folderHeadline(status(held, {})), null);
  for (const putio of ["failed", "unknown", "ok"]) {
    assert.ok(folderHeadline({ ...status(held, { database: "ok", putio }), sync: { in_progress: true } }), putio);
  }
});

test("each reason names the folder and its fix", () => {
  for (const reason of ["missing", "marker", "unwritable", "timeout"]) {
    const line = folderHeadline(status({ state: "held", reason, path: "/downloads", since: "2026-12-02T09:14:03Z" }));
    assert.equal(line.text, "Downloads held: the download folder is not available");
    assert.match(line.fix, /^\/downloads /, reason);
    assert.equal(line.confirm, reason === "marker", reason);
  }
  assert.match(folderHeadline(status({ state: "held", reason: "missing", path: "/downloads" })).fix, /does not create it/);
  assert.match(folderHeadline(status({ state: "held", reason: "marker", path: "/downloads" })).fix, /Use this folder/);
});

test("a reason from a newer daemon still holds the headline", () => {
  const line = folderHeadline(status({ state: "held", reason: "from_a_newer_daemon", path: "/downloads" }));
  assert.equal(line.fix, "/downloads is not available.");
  assert.equal(line.confirm, false);
});

test("Use this folder explains a missing or unwritable folder", () => {
  assert.match(confirmError({ status: 404, error: "folder_missing" }), /does not exist/);
  assert.match(confirmError({ status: 409, error: "not_writable" }), /can't be written/);
  assert.equal(confirmError({ status: 500, error: "boom" }), "boom");
});

test("Settings asks only when the folder changes while the marker rule is on", () => {
  const saved = { target_directory: "/downloads", require_folder_marker: true };
  assert.equal(needsFolderConfirm({ target_directory: "/downloads" }, saved), false);
  assert.equal(needsFolderConfirm({ target_directory: " /downloads " }, saved), false);
  assert.equal(needsFolderConfirm({ target_directory: "/mnt/media" }, saved), true);
  assert.equal(needsFolderConfirm({ target_directory: "/mnt/media", require_folder_marker: false }, saved), false);
  assert.equal(needsFolderConfirm({ target_directory: "/mnt/media" }, {}), true);
  assert.equal(needsFolderConfirm({ target_directory: "" }, saved), false);
});
