// Plan 60: the Tidy folders card's plain functions in ui/layout.js. Run with
// `node --test`; tests/ui_js.rs runs it in cargo test.

import assert from "node:assert/strict";
import { test } from "node:test";
import { describeLayout, layoutBody, layoutExamples, layoutOf } from "../../ui/layout.js";
import { sectionOf } from "../../ui/settings/sections.js";

const OFF = { tv: false, tv_folder: "TV Shows", movies: false, movies_folder: "Movies" };

test("a download body without a layout shows the defaults", () => {
  assert.deepEqual(layoutOf({}), OFF);
  assert.deepEqual(layoutOf({ layout: { tv: true, tv_folder: "Series" } }), { ...OFF, tv: true, tv_folder: "Series" });
});

test("the saved body trims the folders and keeps the switches", () => {
  assert.deepEqual(layoutBody({ tv: true, tv_folder: " Series ", movies: false, movies_folder: "Films/" }), { tv: true, tv_folder: "Series", movies: false, movies_folder: "Films/" });
});

test("the preview says the layout in words", () => {
  assert.equal(describeLayout(OFF), "off");
  assert.equal(describeLayout({ ...OFF, tv: true }), "TV in TV Shows");
  assert.equal(describeLayout({ ...OFF, tv: true, movies: true, movies_folder: "Films" }), "TV in TV Shows, movies in Films");
  assert.equal(describeLayout({ ...OFF, movies: true, movies_folder: "" }), "movies in the download folder");
});

test("the examples follow the switches and the folders", () => {
  assert.deepEqual(layoutExamples(OFF), []);
  assert.deepEqual(layoutExamples({ ...OFF, tv: true, tv_folder: "Series" }), ["Series/Some Show/Season 01/Some Show - S01E02.mkv"]);
  assert.deepEqual(layoutExamples({ ...OFF, tv: true, tv_folder: "", movies: true }), ["Some Show/Season 01/Some Show - S01E02.mkv", "Movies/A Film (2019)/A Film (2019).mkv"]);
});

test("the card is in the Downloads section, after the main card", () => {
  assert.deepEqual(sectionOf("downloads").cards.slice(0, 2), [["download", "Downloads"], ["layout", "Tidy folders"]]);
});
