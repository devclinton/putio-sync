# Feature 072: Usage and error reports from the web UI

**Roadmap**: 072 · **Status**: design approved, not built · **Created**: 2026-12-01

## Why

The 071 branch shipped a UI script with a syntax error that broke the provider settings page.
No test caught it; it was found in a browser on the NAS. The project also has no idea which
pages, settings and features people use, so it cannot tell what to improve or what to drop.

The owner's rule: "that data is important to improve but should be opt in (default on but
ask users)". So people are asked, the answer starts on Yes, and nothing is recorded or sent
until they answer.

## Decisions

These were settled with the owner on 2026-12-01.

1. **Where the data goes.** The UI reports to its own putio-sync server. The server keeps it
   locally (Prometheus counters on `/metrics`, errors in the log ring, the Logs page and the
   Doctor). The same answer also adds a coarse summary to the 058 daily ping.
2. **A built-in receiver.** The project deploys the 058 Cloudflare Worker
   (`packaging/usage-stats-worker/`) at a project address, and that address becomes the
   default `[usage_stats] endpoint`. This changes 058's "no built-in address" rule, and the
   README's "nothing calls home" line becomes "nothing is sent unless you said yes".
3. **What is collected.** Only names from fixed lists in the code (below). No free text.
4. **When to ask.** New installs: a ticked line on the 056 review screen. Existing installs:
   a one-time card after sign-in. One answer per server, kept in the config.
5. **Changing it later.** One switch in Settings › Advanced, the CLI, the config, or an
   environment variable.
6. **How it is built.** Approach A below: the browser reports events to its own server.

## Approaches considered

- **A. The browser reports events to its own server (chosen).** A classic script loaded
  before the module graph catches load and syntax errors. The app reports page, section and
  feature events. The server is the only gate and the only thing that talks to the receiver.
  It sees exactly what was decided, at the cost of a little browser code and one route.
- **B. Infer usage from API traffic.** The API metrics already count routes. But pages that
  call no route of their own (help panel, tour, command palette) are invisible, and a UI that
  fails to load sends nothing, which is the 071 case. Errors would still need A's script.
  Rejected.
- **C. Count in the browser's `localStorage` and send a summary.** Counts split across
  browsers, vanish when site data is cleared, and a UI that fails to load never sends its
  summary. Rejected.
- **Browser straight to a project service.** Needs a CSP change and skips the server's
  "show exactly what is sent" step. Rejected.

## Goals

- See which pages, settings sections and features are used, across installs that said yes.
- Catch front-end errors, above all a script that fails to load or parse, on the user's
  server (Doctor, Logs, `/metrics`) and, as a signature, at the project.
- Ask once, clearly, with Yes as the default, and make the answer easy to change.

## Non-goals

- Session replay, click trails, timings, funnels or per-user analytics.
- Server-side error reporting beyond what 058 crash reports already do.
- A public dashboard for the receiver's data (possible later, not here).

## Anti-goals (a failure even if it works)

- Anything recorded or sent before the person answers.
- Any free text reaching the receiver: a message, URL, path, file name, setting value, host,
  Put.io data, user agent, or IP address.
- The browser talking to anything but its own server.
- A UI error listener that can itself break the UI, or slow page loads noticeably.
- Asking again after a No, or nagging after the card is answered.

## The consent state

`[usage_stats] enabled` is a plain `bool` defaulting to false today, so "never asked" and
"said no" look the same. It becomes three states: **not answered**, **yes**, **no**.

- **FR-001** `enabled` becomes optional (`Option<bool>`). No key is *not answered*,
  `enabled = true` is *yes*, `enabled = false` is *no*. The config writer writes the key
  whenever it is set, including `false`, so an answered No survives every save. Today the
  whole `[usage_stats]` table is skipped when it is at its defaults, so a 058 install that
  never turned it on (or turned it off again) has no key and is asked once. Only installs with
  `enabled = true` count as already answered.
- **FR-002** `PUTIO_SYNC_USAGE_STATS=1|0` sets yes or no and skips the question, for
  packagers and headless setups. It wins over the config the same way other environment
  overrides do.
- **FR-003** While *not answered* or *no*, the server records nothing from the UI and sends
  nothing, the 058 ping included. Two checks replace 058's `active()`: *recording* is
  `enabled == Some(true)`, and *sending* is recording and a non-empty endpoint. Turning it to *no* clears the stored UI counts (FR-016) and resets the UI
  counters on `/metrics` to zero.
- **FR-004** The default `endpoint` is the project's receiver address (a constant). Setting
  `endpoint = ""` turns off sending while keeping local recording. A different address
  still works as in 058.
- **FR-005** The 058 rules for sending stay: at most one attempt a day with random delay,
  10 s timeout, no redirects or cookies, the public-address guard, and the endpoint checks.

## Asking

- **FR-006** **New installs.** The 056 review screen (both the quick path and "I'll set it
  up myself", which ends on the same Review step) has one line above **Start syncing**,
  ticked by default:

  ```
  ☑ Help improve putio-sync
    Records which pages and features are used, and UI errors, on this server,
    and sends a small anonymous summary to the project once a day.
    [See exactly what is sent]
  ```

  **Start syncing** saves yes or no. "See exactly what is sent" shows the JSON from
  `GET /usage-stats` as text.
- **FR-007** **Existing installs.** While *not answered*, a card shows after sign-in, in the
  slot the crash notice uses (after the crash notice if both are due), with the same text,
  **Yes, help improve** (primary) and **No thanks**, and the same "See exactly what is sent".
  Closing or ignoring it leaves the state *not answered*; it shows again on the next page
  load. A click on either button saves the answer and the card does not come back.
- **FR-008** The answer is per server, saved in the config like any setting, so every browser
  and signed-in person sees the same state.

## Changing it later

- **FR-009** Settings › Advanced: the 058 card is renamed **Usage and error reports**. One
  switch controls local recording and the ping together. It shows the state (including *not
  answered*), the exact JSON that would be sent (now with the UI part), when it was last sent,
  and **Reset id**. `PUT /usage-stats {enabled}` keeps working.
- **FR-010** `putio-sync usage-stats enable|disable|show` keeps working and covers the UI
  part.

## What is collected

All names come from fixed lists in the code, checked on the server. Anything not in a list
is dropped, not stored as "other".

- **FR-011** **Pages opened**: `status`, `active`, `queue`, `putio`, `files`, `transfers`,
  `search`, `history`, `stats`, `doctor`, `library`, `logs`, `settings`, `update`, `news`.
  The sign-in and setup pages are not counted: nobody has answered yet when they are seen. The page name only: no hash parameters, file names or search text.
- **FR-012** **Settings sections saved**: the section ids in `ui/settings/sections.js`
  (`general`, `notifications`, `putio`, `downloads`, `rules`, `integrations`, `plugins`,
  `media-server`, `network`, `sign-in`, `advanced`). The section only, never the values.
- **FR-013** **Features used**: a fixed list kept next to the page list, starting with
  command palette opened, tour started, tour finished, help panel opened, guide link
  opened, pick files, release search run, Organise run, plugin workbench opened, provider
  switched, manual sync, clear completed, check for updates, crash report viewed. Adding a
  feature to the list is a normal code change (UI list, server list, and the receiver's
  allow-list).
- **FR-014** **Front-end errors**, of four kinds:
  - `load`: a script or module failed to load or parse (the 071 case).
  - `uncaught`: an uncaught error.
  - `rejection`: an unhandled promise rejection.
  - `api`: an API call that failed with a 5xx status or a network error, by route group
    (the first path segment, from a fixed list) and status code. 4xx answers are expected
    (validation, sign-in) and are not counted.

  Each error carries: kind, error name from a fixed list (`SyntaxError`, `TypeError`,
  `ReferenceError`, `RangeError`, `Error`, `other`), UI file name from the list of shipped
  assets (else `other`), line number, and, for the local log only, the message.

## Where it goes

- **FR-015** **`/metrics`** (feature 003's registry and closed label sets):
  `putio_sync_ui_page_views_total{page}`,
  `putio_sync_ui_settings_saved_total{section}`,
  `putio_sync_ui_features_used_total{feature}`,
  `putio_sync_ui_errors_total{kind,file}`. The metrics contract doc gets these families.
- **FR-016** **Database**: a count per day per name (pages, sections, features) and per
  error signature (kind, name, file, line, version), kept 8 days, so the ping's 7-day
  buckets survive restarts (the NAS restarts weekly).
- **FR-017** **Log ring**: each error is logged at `warn` with kind, file, line and the
  message, through `log_redact`, so it shows on the Logs page.
- **FR-018** **Doctor**: a check that warns when a `load` error was recorded in the last 7
  days on the running version, naming the file and line. Other kinds are listed as
  information, with counts.
- **FR-019** **The daily ping**, schema 2, adds:
  - `ui.pages`, `ui.sections`, `ui.features`: for each listed name, a bucket for the last 7
    days: `0`, `1-5` or `6+`.
  - `ui.errors`: up to 20 signatures (most frequent first), each `{kind, name, file, line,
    count}` with `count` bucketed `1`, `2-10`, `11+`. The version is already in the payload.
    Never the message, a URL or a stack.

  The receiver's `validate.js` accepts schema 1 and schema 2, and checks every new field
  against the same lists. Its daily tallies gain keys such as `page:settings:1-5` and
  `error:load:SyntaxError:provider.js:42`.

## The browser side

- **FR-020** `ui/errors.js` is a classic script (not a module), loaded in `index.html`
  before `app.js`, after `theme.js`. The CSP stays `script-src 'self'`. It listens for
  `error` (capture phase, so script load failures are seen) and `unhandledrejection`. It
  never throws: every handler is wrapped. It keeps at most 20 events in memory and drops
  repeats of the same signature within a page load.
- **FR-021** `app.js` reports page changes from the router, section saves from the settings
  form, and features from the call sites in FR-013. `api.js` reports `api` errors from
  `request`. All go through one small helper that `errors.js` exposes.
- **FR-022** Events are sent in batches to `POST /ui-events` with `fetch(..., {keepalive:
  true})`: when 10 are waiting, after 30 seconds, or when the page is hidden. A failed send
  is dropped, not retried. The browser does not know or check the consent state; the server
  decides (FR-003).
- **FR-023** `errors.js` cannot import `api.js`, so it repeats the small part of
  authentication it needs: the stored token, or the session cookie and its CSRF header, the
  same way `api.js` sends them. With a session cookie, it gets the CSRF value by calling
  `/auth/status` itself the first time it has something to send. Events seen before sign-in
  are held in memory (FR-020's 20) and sent once a send succeeds on the same page load; a
  page closed before then loses them.

## The route

- **FR-024** `POST /ui-events`, same authentication as other routes, body at most 8 KB, at
  most 20 events. Each event is `{type: "page"|"section"|"feature"|"error", name, ...}` with
  the error fields from FR-014. Unknown types and names are dropped one by one; the answer
  is `204` either way, so the browser learns nothing about consent or the lists.
- **FR-025** Rate limit per signed-in identity (token, session or Tailscale login, not IP,
  since a proxy can share one): at most 60 events a minute are counted; the rest are
  dropped.

## Constraints

- The UI stays under its size budget. `errors.js` is small and has no dependencies.
- Strings go in `ui/i18n/en.json` and are translated like other UI strings.
- Messages are shown with `textContent`, never `innerHTML` (058 FR-008).
- The UI node tests (`node --test putio-sync-api/tests/ui/*.test.mjs`) cover the event
  helper, the lists, the batching, and `errors.js` not throwing. CI does not run them.
- A CHANGELOG line goes in with each change, and the README's privacy section is updated in
  the same change as the built-in endpoint.

## Order of work

1. Consent state (FR-001 to FR-005) and the renamed Settings card (FR-009, FR-010).
2. Route, lists, counters, database, log and Doctor (FR-011 to FR-018, FR-024, FR-025).
3. Browser side (FR-020 to FR-023).
4. Asking: review screen line and sign-in card (FR-006 to FR-008).
5. Ping schema 2 and the receiver's validator (FR-019), then deploying the Worker and setting
   the default endpoint (FR-004). Nothing reaches the project until this step.

## Calls made while writing this up

The owner should check these; they were not discussed.

- 058 installs that are off are asked once (FR-001), since "never turned on" and "turned off"
  look the same in today's config.
- Sign-in and setup pages are not counted (FR-011).
- Events from before sign-in are held and sent after it on the same page load (FR-023).
- The rate limit is per identity, not per IP (FR-025).
- The file label is a shipped UI asset name or `other`; scripts loaded by plugins or the
  workbench count as `other`. The list is generated from `ui/` at build time, next to how
  `/assets` is served.
- Database rows are keyed by version; the Doctor's `load` warning only looks at the running
  version, and old rows age out with the 8 days.
- The receiver already caps each field at 200 distinct values a day (058), which bounds the
  new error keys.

## Left to the builder

- The project receiver's address and the Worker deploy (the owner deploys it).
- The exact text of the card and the review line, within the meaning above.
- Table layout for FR-016, and how the route groups and asset list are generated.
- Whether the feature list is one shared JSON file read by both the UI and the server, or
  two lists with a test that they match.
