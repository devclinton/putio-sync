// Asking whether to help improve putio-sync (feature 072). Until the question is answered
// nothing is recorded or sent. The card is shown once after sign-in; the setup wizard's
// Review step asks with a ticked box instead. Closing the card without a choice saves nothing.
//
// The pure parts (the text, the state, the defaults) import nothing, so tests can load them
// in Node; the parts that build the page load app.js and api.js when they run.

/** What the answer lets putio-sync do, shown wherever the question is asked */
export const CONSENT_TEXT = "Records which pages and features are used, and UI errors, on this server, and sends a small anonymous summary to the project once a day.";

/** `"ask"` only while the question is unanswered */
export function consentState(view) {
  return view && view.answer === "unanswered" ? "ask" : "done";
}

/** The setup checkbox starts ticked: the person can still untick it before starting */
export function reviewDefaults() {
  return { checked: true };
}

/** The answer setup saves: the box's state if a Review step showed it, else null (unanswered) */
export function usageAnswerToSend(state) {
  const box = state && state.usageAnswer;
  return box && typeof box.checked === "boolean" ? box.checked : null;
}

/** The exact JSON that would be sent, in a closed <details>; `load` returns the payload */
function sentDetails(h, load) {
  const pre = h("pre", { class: "usage-json", tabindex: "0", "aria-label": "Usage stats payload" });
  const details = h("details", {}, h("summary", { text: "See exactly what is sent" }), pre);
  let loaded = false;
  details.addEventListener("toggle", async () => {
    if (!details.open || loaded) return;
    try {
      pre.textContent = JSON.stringify(await load(), null, 2);
      loaded = true;
    } catch {
      pre.textContent = "Could not load what would be sent.";
    }
  });
  return details;
}

/**
 * The card asking the question. `onAnswer(enabled)` saves it and returns a promise; the card
 * disables its buttons meanwhile. `load` returns the payload for "See exactly what is sent".
 */
export async function consentCard(onAnswer, load) {
  const { h, toastError } = await import("./app.js");
  const yes = h("button", { type: "button", class: "btn btn-primary" }, "Yes, help improve");
  const no = h("button", { type: "button", class: "btn" }, "No thanks");
  const answer = (enabled) => async () => {
    yes.disabled = no.disabled = true;
    try {
      await onAnswer(enabled);
    } catch (e) {
      yes.disabled = no.disabled = false;
      toastError(e);
    }
  };
  yes.addEventListener("click", answer(true));
  no.addEventListener("click", answer(false));
  return h(
    "section",
    { class: "notice consent", role: "region", "aria-label": "Usage and error reports" },
    h("h2", { text: "Help improve putio-sync?" }),
    h("p", { class: "muted", text: CONSENT_TEXT }),
    sentDetails(h, load),
    h("p", { class: "muted small", text: "You can change this any time in Settings › Advanced › Usage and error reports." }),
    h("div", { class: "crash-actions" }, yes, no),
  );
}

/**
 * Once per page load after sign-in: ask, if the question is unanswered. Resolves false when
 * the check failed, so the next page tries again.
 */
export async function checkConsent() {
  const slot = document.getElementById("consent");
  if (!slot) return true;
  try {
    const { get, put } = await import("./api.js");
    const view = await get("/usage-stats");
    if (consentState(view) !== "ask") {
      slot.replaceChildren();
      return true;
    }
    const card = await consentCard(
      async (enabled) => {
        await put("/usage-stats", { enabled });
        slot.replaceChildren();
      },
      async () => (await get("/usage-stats")).payload,
    );
    slot.replaceChildren(card);
    return true;
  } catch (e) {
    return e?.status === 404 || e?.status === 503; // no config folder, or still in setup: nothing to ask
  }
}

/**
 * The setup wizard's Review line: a checkbox, ticked, with the same text and the JSON.
 * `state.usageAnswer` holds the box (read by the wizard when it saves); `load` returns the payload and
 * `h` is the page's element builder.
 */
export function reviewLine(state, load, h, env) {
  state.usageAnswer ??= reviewDefaults();
  const box = h("input", { type: "checkbox", id: "setup-usage-stats" });
  box.checked = state.usageAnswer.checked;
  box.addEventListener("change", () => (state.usageAnswer.checked = box.checked));
  const note = h("p", { class: "muted", role: "note", hidden: true });
  // `env` resolves to `{env_override, enabled}`: with PUTIO_SYNC_USAGE_STATS set the box shows the
  // answer it gives, can't be changed, and setup saves nothing for it
  Promise.resolve(env?.()).then(
    (v) => {
      if (!v || !v.env_override) return;
      box.checked = Boolean(v.enabled);
      box.disabled = true;
      state.usageAnswer = { locked: true };
      note.hidden = false;
      note.textContent = "Set by PUTIO_SYNC_USAGE_STATS";
    },
    () => {},
  );
  return h(
    "div",
    { class: "setup-usage" },
    h("label", { class: "field check", for: "setup-usage-stats" }, box, h("span", { text: "Help improve putio-sync" })),
    note,
    h("p", { class: "muted", text: CONSENT_TEXT }),
    sentDetails(h, load),
  );
}
