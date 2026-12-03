// Feature 072: asking whether to send usage and error reports (ui/consent.js).
// Run with `node --test`; tests/ui_js.rs runs it in cargo test.

import assert from "node:assert/strict";
import { test } from "node:test";
import { CONSENT_TEXT, consentState, reviewDefaults, usageAnswerToSend } from "../../ui/consent.js";

test("only an unanswered question is asked", () => {
  assert.equal(consentState({ answer: "unanswered" }), "ask");
  assert.equal(consentState({ answer: "yes" }), "done");
  assert.equal(consentState({ answer: "no" }), "done");
  assert.equal(consentState({}), "done", "an old daemon without `answer` is not asked");
  assert.equal(consentState(null), "done");
});

test("the setup checkbox starts ticked", () => {
  assert.deepEqual(reviewDefaults(), { checked: true });
});

test("the shared text says what is recorded and sent", () => {
  assert.equal(
    CONSENT_TEXT,
    "Records which pages and features are used, and UI errors, on this server, and sends a small anonymous summary to the project once a day.",
  );
});

test("setup sends an answer only when a Review box was shown", () => {
  assert.equal(usageAnswerToSend({}), null);
  assert.equal(usageAnswerToSend(null), null);
  assert.equal(usageAnswerToSend({ usageAnswer: reviewDefaults() }), true);
  assert.equal(usageAnswerToSend({ usageAnswer: { checked: false } }), false);
});

test("both Review steps render the box and finish never defaults it", async () => {
  const { readFileSync } = await import("node:fs");
  const src = readFileSync(new URL("../../ui/pages/setup.js", import.meta.url), "utf8");
  assert.equal(src.match(/reviewLine\(state/g).length, 2, "quick and manual Review steps");
  assert.ok(!src.includes("reviewDefaults"), "finish must not default the answer");
  // a rejecting usage PUT is caught on its own, before /setup/finish
  assert.match(src, /try \{\s*await call\("PUT", "\/setup\/usage-stats"[^]*?\} catch \{[^]*?\}\s*\}\s*res = await call\("POST", "\/setup\/finish"\)/);
});

test("review box is locked and unsaved when PUTIO_SYNC_USAGE_STATS decides", async () => {
  const { reviewLine, usageAnswerToSend } = await import("../../ui/consent.js");
  const h = (tag, attrs = {}, ...kids) => {
    const el = { tag, attrs, kids, listeners: {}, addEventListener: (t, f) => (el.listeners[t] = f) };
    for (const k of ["text"]) if (attrs[k]) el.textContent = attrs[k];
    return el;
  };
  const find = (n, pred) => (pred(n) ? n : (n.kids || []).flat().filter((k) => k && k.tag).map((k) => find(k, pred)).find(Boolean));
  const state = {};
  const line = reviewLine(state, async () => ({}), h, async () => ({ env_override: true, enabled: false }));
  await new Promise((r) => setTimeout(r, 0));
  const box = find(line, (n) => n.attrs?.type === "checkbox");
  assert.equal(box.disabled, true);
  assert.equal(box.checked, false);
  const note = find(line, (n) => n.attrs?.role === "note");
  assert.equal(note.hidden, false);
  assert.equal(note.textContent, "Set by PUTIO_SYNC_USAGE_STATS");
  assert.equal(usageAnswerToSend(state), null);
});
