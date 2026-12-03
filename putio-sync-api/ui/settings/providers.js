// Providers section (feature 071): every provider this version has, signed in or not.
// Paste a token to sign in (it is checked with the provider first), sign out of one that
// is not the default, make another the default, and see how much of each account is in
// use. A provider without a storage quota (Real-Debrid) says so. Adding a provider,
// signing out and changing the default take effect after a restart, and the card says so.

import { del, get, put } from "../api.js";
import { confirm, docs, h, toast } from "../app.js";
import { standing, usageLines } from "../provider.js";
import { quiet, reason } from "./form.js";

const TOKEN_HELP = {
  putio: "From put.io: Settings › Applications › your app › Token, or putio-sync login in a terminal.",
  "real-debrid": "From real-debrid.com/apitoken (sign in there first), or sign in with a code: putio-sync login --provider real-debrid --device.",
};

export function cards(ctx) {
  const card = h("section", { class: "card", id: "card-providers" });
  const notice = h("div", { class: "spaced", role: "status", "aria-live": "polite" });
  let restart = false;

  const say = (answer) => {
    restart ||= Boolean(answer.restart);
    toast(answer.message);
    notice.replaceChildren(
      ...(restart ? [h("p", { class: "warn-text", text: "Restart putio-sync for the provider changes to take effect." })] : []),
    );
  };

  const run = async (button, fn) => {
    button.disabled = true;
    try {
      const answer = await fn();
      say(answer);
      draw(answer.providers);
    } catch (e) {
      if (!quiet(e)) toast(reason(e), "error");
      if (button.isConnected) button.disabled = false;
    }
  };

  const usage = (row) => {
    const out = h("p", { class: "muted small" });
    if (!row.in_use) return out;
    out.textContent = "Reading usage…";
    get(`/providers/${encodeURIComponent(row.name)}/usage`)
      // One text node a line, so each line is translated on its own
      .then((u) => {
        const lines = usageLines(u).map((line) => h("span", { text: line }));
        out.replaceChildren(...lines.flatMap((span, i) => (i ? [" · ", span] : [span])));
      })
      .catch((e) => (out.textContent = quiet(e) ? "" : `Usage could not be read: ${reason(e)}`));
    return out;
  };

  const item = (row) => {
    const id = `provider-token-${row.name}`;
    const token = h("input", { class: "input grow", id, type: "password", autocomplete: "off", spellcheck: "false", placeholder: row.signed_in ? "Paste a new token to replace it" : "Paste the API token" });
    const save = h("button", { type: "submit", class: "btn btn-small" }, row.signed_in ? "Replace token" : "Sign in");
    const form = h(
      "form",
      {
        class: "toolbar",
        onsubmit: (ev) => {
          ev.preventDefault();
          const value = token.value.trim();
          if (!value) return toast("Paste a token first", "error");
          run(save, () => put(`/providers/${encodeURIComponent(row.name)}/token`, { token: value }));
        },
      },
      h("label", { class: "visually-hidden", for: id, text: `${row.label} API token` }),
      token,
      save,
    );
    const makeDefault = h("button", { type: "button", class: "btn btn-small" }, "Make default");
    makeDefault.onclick = async () => {
      const ok = await confirm({
        title: `Make ${row.label} the default provider?`,
        text: "New transfers, watch folders, Radarr and Sonarr go to the default provider unless they name another. Both stay signed in. This takes effect after a restart.",
        verb: "Make default",
      });
      if (ok) run(makeDefault, () => put("/providers", { default: row.name }));
    };
    const signOut = h("button", { type: "button", class: "btn btn-small" }, "Sign out");
    signOut.onclick = async () => {
      const ok = await confirm({
        title: `Sign out of ${row.label}?`,
        text: "Its token is removed from the config file and it is switched off. Watch folders and categories sent to it go to the default provider again. Files already downloaded stay.",
        verb: "Sign out",
      });
      if (ok) run(signOut, () => del(`/providers/${encodeURIComponent(row.name)}`));
    };
    const other = row.signed_in && !row.default;
    return h(
      "div",
      { class: "registry-entry", id: `provider-${row.name}` },
      h(
        "div",
        { class: "toolbar" },
        h("strong", { text: row.label }),
        h("span", { class: `badge ${row.in_use ? "ok" : row.signed_in ? "warn" : ""}`, text: standing(row) }),
        other ? makeDefault : null,
        other ? signOut : null,
      ),
      usage(row),
      form,
      TOKEN_HELP[row.name] ? h("p", { class: "muted small", text: TOKEN_HELP[row.name] }) : null,
    );
  };

  const draw = (rows) => {
    if (!ctx.alive()) return;
    card.replaceChildren(
      h("h2", { text: "Providers" }),
      h(
        "p",
        { class: "muted" },
        "The accounts putio-sync downloads from. Each file is downloaded from the provider that holds it. Tokens are checked with the provider before they are saved, and never shown again. ",
        docs("guides/two-providers", null, "How two providers work together"),
      ),
      h("div", { class: "stack" }, rows.map(item)),
      notice,
    );
  };

  const load = async () => {
    card.replaceChildren(h("h2", { text: "Providers" }), h("p", { class: "muted", text: "Loading…" }));
    try {
      draw((await get("/providers")).providers);
      ctx.report("providers", { dirty: false, problem: false });
    } catch (e) {
      if (!ctx.alive() || quiet(e)) return;
      ctx.report("providers", { problem: true });
      card.replaceChildren(h("h2", { text: "Providers" }), h("p", { class: "error-text", text: reason(e) }), h("button", { type: "button", class: "btn spaced", onclick: load }, "Retry"));
    }
  };
  load();
  return [card];
}
