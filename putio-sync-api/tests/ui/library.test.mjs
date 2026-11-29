// Feature 063: the Library check's sections, fixes and reasons in ui/library.js.
// Run with `node --test`; tests/ui_js.rs runs it in cargo test.

import assert from "node:assert/strict";
import { test } from "node:test";
import { KINDS, fixable, reasonText, sections } from "../../ui/library.js";

const row = (kind, id, fix, extra = {}) => ({ key: `${kind}:${id}`, kind, name: `f${id}.mkv`, path: `/f${id}.mkv`, size: 7, fix, ...extra });

test("each kind has at most one fix, and only the Put.io delete is marked dangerous", () => {
  assert.deepEqual(KINDS.map((k) => [k.kind, k.fix]), [
    ["not_downloaded", "download"],
    ["incomplete", "requeue"],
    ["failed_check", "requeue"],
    ["left_on_putio", "delete_putio"],
    ["gone_from_putio", null],
    ["arr_waiting", null],
  ]);
  assert.deepEqual(KINDS.filter((k) => k.danger).map((k) => k.kind), ["left_on_putio"]);
  for (const k of KINDS) assert.equal(Boolean(k.verb), Boolean(k.fix), k.kind);
});

test("sections follow the page order and leave empty kinds out", () => {
  assert.deepEqual(sections(null), []);
  const snapshot = {
    counts: { not_downloaded: 1, incomplete: 0, failed_check: 0, left_on_putio: 700, gone_from_putio: 0, arr_waiting: 1 },
    rows: [row("arr_waiting", "abc"), row("left_on_putio", 2, "delete_putio"), row("not_downloaded", 1, "download")],
  };
  const list = sections(snapshot);
  assert.deepEqual(list.map((s) => s.kind), ["not_downloaded", "left_on_putio", "arr_waiting"]);
  // The count is the snapshot's, which may be more than the rows sent
  assert.deepEqual(list.map((s) => [s.rows.length, s.total]), [[1, 1], [1, 700], [1, 1]]);
});

test("a fix request carries only rows of the section that offer its fix", () => {
  const [section] = sections({ counts: { incomplete: 3 }, rows: [row("incomplete", 1, "requeue"), row("incomplete", 2, "requeue"), row("incomplete", 3)] });
  assert.deepEqual(fixable(section, ["incomplete:1", "incomplete:3", "left_on_putio:9", "incomplete:2"]), ["incomplete:1", "incomplete:2"]);
  assert.deepEqual(fixable(section, ["incomplete:1", "incomplete:2"], 1), ["incomplete:1"]);
  assert.deepEqual(fixable(section, []), []);
});

test("reasons read as words, and an unknown code shows nothing", () => {
  assert.equal(reasonText({ reason: "queue_failed" }), "The download failed");
  assert.equal(reasonText({ reason: "wrong_size" }), "Not the size Put.io has");
  assert.equal(reasonText({ reason: "from_a_newer_daemon" }), "");
  assert.equal(reasonText({}), "");
});
