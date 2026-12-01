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
