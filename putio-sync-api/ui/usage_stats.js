// Anonymous usage stats card (feature 058, part 2), loaded when Settings › Advanced opens.
// Off by default. The exact JSON that would be sent is shown (as text) before and after the
// toggle; nothing is sent from the browser.

import { get, post, put } from "./api.js";
import { h, toast, toastError } from "./app.js";
import { CONSENT_TEXT } from "./consent.js";
import { dateTime } from "./format.js";

/** Fill `card` (a section element) with the usage stats controls */
export async function fillUsageStats(card, alive = () => true) {
  const box = h("input", { type: "checkbox", id: "set-usage-stats-enabled" });
  const pre = h("pre", { class: "usage-json", tabindex: "0", "aria-label": "Usage stats payload" });
  const status = h("p", { class: "muted", role: "status" });
  const reset = h("button", { type: "button", class: "btn" }, "Reset id");
  const locked = h("p", { class: "muted", role: "note", hidden: true });
  const show = (v) => {
    box.checked = v.enabled;
    box.dataset.locked = v.env_override ? "1" : "";
    // PUTIO_SYNC_USAGE_STATS decides the answer: a saved one would change nothing
    box.disabled = Boolean(v.env_override);
    locked.hidden = !v.env_override;
    locked.textContent = v.env_override ? "Set by PUTIO_SYNC_USAGE_STATS" : "";
    pre.textContent = JSON.stringify(v.payload, null, 2);
    status.textContent = v.answer === "unanswered"
      ? "Not answered yet: nothing is recorded or sent."
      : !v.enabled
      ? "Off: nothing is recorded or sent."
      : !v.endpoint_set
        ? "On, but no receiver is set up yet, so nothing is sent."
        : v.last_sent
          ? `Last sent ${dateTime(v.last_sent)}.`
          : "On: sent about once a day. Not sent yet.";
  };
  const run = async (fn, undo) => {
    box.disabled = reset.disabled = true;
    let v = null;
    try {
      v = await fn();
      show(v);
      toast(v.message);
    } catch (e) {
      undo?.();
      toastError(e);
    } finally {
      box.disabled = Boolean(v?.env_override ?? box.dataset.locked === "1");
      reset.disabled = false;
    }
  };
  box.addEventListener("change", () => run(() => put("/usage-stats", { enabled: box.checked }), () => (box.checked = !box.checked)));
  reset.addEventListener("click", () => run(() => post("/usage-stats/reset-id", {})));
  try {
    show(await get("/usage-stats"));
  } catch (e) {
    if (alive()) card.append(h("p", { class: "error-text", text: e.error || String(e) }));
    return;
  }
  if (!alive()) return;
  card.replaceChildren(
    h("h2", { text: "Usage and error reports" }),
    h("p", { class: "muted", text: "Off until you say yes. The summary has a random id, version, install kind, OS, which features are on, rough size buckets, and counts of pages, features and UI errors. Never names, paths, hosts, Put.io data or tokens." }),
    h("label", { class: "field check", for: "set-usage-stats-enabled" }, box, h("span", { text: "Help improve putio-sync" })),
    locked,
    h("p", { class: "muted", text: CONSENT_TEXT }),
    status,
    h("h3", { text: "This is exactly what would be sent" }),
    pre,
    h("div", { class: "form-foot" }, reset, h("small", { class: "muted", text: "Makes a new random id; the old one is forgotten." })),
  );
}
