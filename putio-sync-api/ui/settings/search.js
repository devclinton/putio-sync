// Release search card (feature 068): the Torznab feed of your own Prowlarr or Jackett and
// its API key, with a Test button. The key is shown masked and is sent to that server only.

import { post } from "../api.js";
import { docs, h } from "../app.js";
import { quiet, reason } from "./form.js";

export const SEARCH = {
  id: "search",
  key: "search",
  title: "Release search",
  fields: [
    ["kind", "Search server", null, [
      ["prowlarr", "Prowlarr", "http://prowlarr.lan:9696/1/api"],
      ["jackett", "Jackett", "http://jackett.lan:9117/api/v2.0/indexers/all/results/torznab"],
    ]],
    ["timeout_secs", "Time limit (s)", "1 to 120", "n", 1, 120],
    ["limit", "Results per search", "1 to 100", "n", 1, 100],
  ],
  advanced: ["timeout_secs", "limit"],
  extra: searchExtra,
};

/** The groups whose fields the settings catalog lists (061) */
export const groups = [SEARCH];

function searchExtra(data) {
  const id = "set-search-api_key";
  const key = h("input", { class: "input", id, type: "password", autocomplete: "off", spellcheck: "false" });
  key.value = data.api_key || "";
  const url = h("input", { class: "input", id: "set-search-url", type: "url", inputmode: "url", dir: "ltr", autocomplete: "off", spellcheck: "false" });
  url.value = data.url || "";
  const read = () => ({ url: url.value.trim(), api_key: key.value.trim() });
  const out = h("div", { class: "spaced", role: "status", "aria-live": "polite" });
  const test = async (ev) => {
    const button = ev.currentTarget;
    const form = button.closest("form");
    const value = (name) => form.querySelector(`#set-search-${name}`)?.value;
    button.disabled = true;
    out.replaceChildren(h("p", { class: "muted", text: "Testing…" }));
    try {
      const answer = await post("/settings/search/test", {
        search: { kind: value("kind"), timeout_secs: Number(value("timeout_secs")) || 15, limit: Number(value("limit")) || 50, ...read() },
      });
      const lines = [h("p", { class: answer.ok ? "ok-text" : "error-text", text: answer.message })];
      if (answer.ok && answer.server_title) lines.push(h("p", { class: "muted small" }, h("bdi", { text: answer.server_title })));
      if (answer.ok && answer.search === false) lines.push(h("p", { class: "warn-text", text: "This feed says it does not take a plain search." }));
      out.replaceChildren(...lines);
    } catch (e) {
      if (!quiet(e)) out.replaceChildren(h("p", { class: "error-text", text: reason(e) }));
    }
    if (button.isConnected) button.disabled = false;
  };
  const nodes = h(
    "div",
    { class: "spaced" },
    h("label", { class: "field", for: "set-search-url" }, h("span", { text: "Torznab feed address" }), url, h("small", { text: "Copied from your search server, without the API key. Empty turns release search off." })),
    h("label", { class: "field", for: id }, h("span", { text: "API key" }), key, h("small", { text: "From your search server's settings. Kept secret, and sent to that server only." })),
    h("div", { class: "toolbar" }, h("button", { type: "button", class: "btn", onclick: test }, "Test server")),
    out,
    h("p", { class: "muted small" }, "putio-sync holds no indexers. Searches go to your own server, and a result is added to your account only when you press Add. ", docs("release-search", "", "How it works")),
  );
  return { nodes, read };
}
