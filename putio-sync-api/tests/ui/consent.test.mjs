// Feature 072: asking whether to send usage and error reports (ui/consent.js).
// Run with `node --test`; tests/ui_js.rs runs it in cargo test.

import assert from "node:assert/strict";
import { test } from "node:test";
import { CONSENT_TEXT, consentState, reviewDefaults } from "../../ui/consent.js";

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
