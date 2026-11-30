// Feature 068: the words and choices of the Release search page (ui/search.js) and where
// its settings card lives. Run with `node --test`; tests/ui_js.rs runs it in cargo test.

import assert from "node:assert/strict";
import { test } from "node:test";
import { MAX_QUERY, addHint, folderChoices, notAddable, pick, publishedIso, searchPath, swarm, verdict } from "../../ui/search.js";
import { fieldId, sectionOf, sectionOfKey } from "../../ui/settings/sections.js";

test("a search path encodes the words and nothing else", () => {
  assert.equal(searchPath("  ubuntu 24.04 "), "/search?q=ubuntu%2024.04");
  assert.equal(searchPath("a&apikey=x#y"), "/search?q=a%26apikey%3Dx%23y");
  assert.equal(searchPath(""), null);
  assert.equal(searchPath("   "), null);
  assert.equal(searchPath(null), null);
  assert.equal(decodeURIComponent(searchPath("x".repeat(500)).split("=")[1]).length, MAX_QUERY);
});

test("each check answer has a badge", () => {
  assert.equal(verdict(undefined), null);
  assert.deepEqual([verdict({ verdict: "passed" }).tone, verdict({ verdict: "passed" }).text], ["ok", "Passed"]);
  const no = verdict({ verdict: "rejected", reason: "It holds an .exe file." });
  assert.equal(no.tone, "bad");
  assert.equal(no.title, "It holds an .exe file.");
  const dry = verdict({ verdict: "rejected", reason: "It holds an .exe file.", dry_run: true });
  assert.equal(dry.tone, "warn");
  assert.equal(dry.title, "It holds an .exe file.");
  assert.match(dry.note, /Dry run/);
  assert.equal(verdict({ verdict: "rejected" }).title, "The release check rejected this result.");
  assert.equal(verdict({ verdict: "off" }).text, "Check is off");
  assert.equal(verdict({ verdict: "unknown" }).tone, "warn");
  assert.equal(verdict({ verdict: "something new" }).text, "Unknown");
});

test("a result that cannot be added says why", () => {
  assert.equal(notAddable("magnet"), null);
  assert.equal(notAddable("hash"), null);
  assert.equal(notAddable("link"), null);
  assert.match(notAddable("other_host"), /away from your search server/);
  assert.match(notAddable("none"), /no magnet link/);
});

test("the Add hint says what is fetched, and what a magnet-only provider refuses", () => {
  assert.match(addHint("link", true), /uploads it/);
  assert.match(addHint("link", false), /magnet links only/);
  assert.match(addHint("hash", true), /info hash/);
  assert.equal(addHint("magnet", false), "Adds the magnet link.");
});

test("folder choices are the default and the folders by name", () => {
  const items = [
    { id: 7, name: "tv", file_type: "FOLDER" },
    { id: 9, name: "movie.mkv", file_type: "VIDEO" },
    { id: 3, name: "Films", file_type: "FOLDER" },
    null,
  ];
  assert.deepEqual(folderChoices(items), [
    { value: "0", label: "Default folder" },
    { value: "3", label: "Films" },
    { value: "7", label: "tv" },
  ]);
  assert.deepEqual(folderChoices(undefined), [{ value: "0", label: "Default folder" }]);
});

test("a pick names the result by id and the folder only when one is chosen", () => {
  assert.deepEqual(pick("abc.3", "0"), { id: "abc.3" });
  assert.deepEqual(pick("abc.3", ""), { id: "abc.3" });
  assert.deepEqual(pick("abc.3", "42"), { id: "abc.3", parent_id: 42 });
  assert.deepEqual(pick("abc.3", "f-1"), { id: "abc.3", parent_id: "f-1" });
  assert.deepEqual(pick("abc.3", "0", true), { id: "abc.3", force: true });
});

test("seeders and peers share a cell", () => {
  assert.equal(swarm(12, 3), "12 / 3");
  assert.equal(swarm(0, null), "0 / —");
  assert.equal(swarm(null, undefined), "—");
});

test("the settings card is in Integrations", () => {
  assert.ok(sectionOf("integrations").cards.some(([id, title]) => id === "search" && title === "Release search"));
  assert.equal(sectionOfKey("search.url"), "integrations");
  assert.equal(fieldId("search.api_key"), "set-search-api_key");
});

test("a publish time in seconds becomes the ISO text the age column reads", () => {
  assert.equal(publishedIso(1546300800), "2019-01-01T00:00:00.000Z");
  for (const none of [null, undefined, 0, -5, "x", Number.NaN, 1e18]) assert.equal(publishedIso(none), null);
});
