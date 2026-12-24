// Display formats (Tasks/51): clock, date and size units chosen per browser. Node has no
// window or localStorage, so most tests run without them; one installs a stub.

import assert from "node:assert/strict";
import { afterEach, test } from "node:test";
import * as display from "../../ui/display.js";
import { rate } from "../../ui/bandwidth.js";
import { bytes, dateTime, hourCycle, isoDay, speed } from "../../ui/format.js";

afterEach(() => {
  delete globalThis.localStorage;
  display.reset();
});

// 23 December 2026, 15:05 and 00:05 local time (no zone dependence)
const PM = new Date(2026, 11, 23, 15, 5).toISOString();
const MIDNIGHT = new Date(2026, 11, 23, 0, 5).toISOString();

test("defaults are today's output", () => {
  assert.deepEqual(display.get(), { clock: "auto", date: "auto", size: "binary" });
  assert.equal(bytes(1536), "1.5 KB");
  assert.equal(bytes(1023), "1023 B");
  assert.equal(bytes(1024), "1.0 KB");
  assert.equal(dateTime(PM), new Date(PM).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" }));
  assert.equal(dateTime(null), "—");
  assert.equal(dateTime("nonsense"), "—");
});

test("24-hour and 12-hour clock", () => {
  display.set({ clock: "24" });
  assert.match(dateTime(PM), /15:05/);
  assert.match(dateTime(MIDNIGHT), /00:05/);
  display.set({ clock: "12" });
  assert.match(dateTime(PM), /3:05/);
  assert.match(dateTime(PM), /PM|pm|p\.\s?m\./i);
});

test("year-month-day date", () => {
  display.set({ date: "iso" });
  assert.match(dateTime(PM), /^2026-12-23 /);
  display.set({ clock: "24" });
  assert.equal(dateTime(PM), "2026-12-23 15:05");
  assert.equal(dateTime(MIDNIGHT), "2026-12-23 00:05");
  display.set({ clock: "12" });
  assert.match(dateTime(PM), /^2026-12-23 .*3:05/);
});

test("decimal sizes at the boundaries", () => {
  display.set({ size: "decimal" });
  assert.equal(bytes(999), "999 B");
  assert.equal(bytes(1000), "1.0 kB");
  assert.equal(bytes(1500), "1.5 kB");
  assert.equal(bytes(1e6), "1.0 MB");
  assert.equal(bytes(1e9), "1.0 GB");
  assert.equal(bytes(null), "—");
  assert.equal(speed(1500), "1.5 kB/s");
  display.set({ size: "binary" });
  assert.equal(bytes(1000), "1000 B");
  assert.equal(bytes(1e6), "976.6 KB");
});

test("unknown values fall back to the default", () => {
  display.set({ clock: "banana", date: 7, size: null });
  assert.deepEqual(display.get(), { clock: "auto", date: "auto", size: "binary" });
  display.set({ size: "decimal" });
  display.set({ clock: "nope" });
  assert.deepEqual(display.get(), { clock: "auto", date: "auto", size: "decimal" });
});

test("a corrupt or partly valid stored value falls back", () => {
  for (const stored of ["{not json", "null", "[]", "42", '{"clock":"99","date":"iso","size":"x"}']) {
    globalThis.localStorage = { getItem: () => stored, setItem() {} };
    display.reload();
    const got = display.get();
    assert.equal(got.clock, "auto", stored);
    assert.equal(got.size, "binary", stored);
    assert.equal(got.date, stored.includes('"iso"') ? "iso" : "auto", stored);
  }
});

test("a stored choice is read, and a change is saved", () => {
  const store = { "putio-sync.display": JSON.stringify({ size: "decimal", clock: "24" }) };
  globalThis.localStorage = { getItem: (k) => store[k] ?? null, setItem: (k, v) => (store[k] = v) };
  display.reload();
  assert.equal(bytes(1500), "1.5 kB");
  display.set({ date: "iso" });
  assert.deepEqual(JSON.parse(store["putio-sync.display"]), { clock: "24", date: "iso", size: "decimal" });
});

test("storage that throws is tolerated", () => {
  globalThis.localStorage = {
    getItem() {
      throw new Error("blocked");
    },
    setItem() {
      throw new Error("blocked");
    },
  };
  display.reload();
  assert.equal(display.get().size, "binary");
  display.set({ size: "decimal" });
  assert.equal(bytes(1500), "1.5 kB");
});

test("works with no window or document", () => {
  assert.equal(typeof window, "undefined");
  assert.doesNotThrow(() => display.set({ clock: "24" }));
});

test("a value that rounds up to a full unit moves to the next unit", () => {
  assert.equal(bytes(1024 * 1024 - 1), "1.0 MB");
  display.set({ size: "decimal" });
  assert.equal(bytes(999_949), "999.9 kB");
  assert.equal(bytes(999_950), "1.0 MB");
  assert.equal(bytes(999_999), "1.0 MB");
});

test("a bandwidth limit follows the size unit", () => {
  assert.equal(rate(5242880), "5.0 MB/s");
  assert.equal(rate(524288), "512 KB/s");
  display.set({ size: "decimal" });
  assert.equal(rate(5_000_000), "5.0 MB/s");
  assert.equal(rate(512_000), "512 kB/s");
  assert.equal(rate(999), "999 B/s");
  assert.equal(rate("unlimited"), "Unlimited");
});

test("views with their own time and date wording follow the choice", () => {
  const d = new Date(2026, 11, 3, 15, 5);
  assert.deepEqual(hourCycle(), {});
  assert.deepEqual(hourCycle({ hour12: false }), { hour12: false });
  assert.equal(isoDay(d), null);
  display.set({ clock: "12", date: "iso" });
  assert.deepEqual(hourCycle({ hour12: false }), { hourCycle: "h12" });
  assert.equal(isoDay(d), "2026-12-03");
  display.set({ clock: "24" });
  assert.deepEqual(hourCycle(), { hourCycle: "h23" });
});
