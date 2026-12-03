# Usage and error reports from the web UI (072) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The web UI reports which pages, settings sections and features are used, plus front-end errors, to its own server. This only happens after the person answers a one-time question that starts on Yes. The server counts locally and adds a coarse summary to the 058 daily ping.

**Architecture:** A classic script, `ui/errors.js`, loads before the module graph. It catches load and parse errors and exposes one reporting function that the app calls. Batches go to `POST /ui-events`. That route is the only gate: it drops everything unless the answer is yes, checks every name against fixed lists in `putio-sync-core`, and updates Prometheus counters, a daily-count table and the log ring. The 058 ping (schema 2) reads the table.

**Tech Stack:** Rust (axum, sqlx/SQLite, prometheus, serde), plain ES modules with no build step, `node --test`, and a Cloudflare Worker (JS).

**Spec:** `specs/072-ui-telemetry/spec.md`. Read it first: FR numbers below refer to it.

## Global Constraints

- Nothing is recorded or sent unless the answer is yes (`enabled == Some(true)`, or `PUTIO_SYNC_USAGE_STATS=1`).
- No free text ever reaches the receiver: no message, URL, path, setting value, host or user agent.
- The browser talks only to its own server. The CSP stays `script-src 'self'`, and `index.html` keeps no inline script (the `index_has_no_inline_script` test).
- The UI assets stay under 512 KB in total (the `assets_total_under_512kb` test).
- User-visible strings go in `putio-sync-api/ui/i18n/en.json`. Report text is shown with `textContent`, never `innerHTML`.
- Every change a user notices adds a line under **Unreleased** in `CHANGELOG.md` in the same commit. Spec-only or test-only commits end with `[skip changelog]`.
- Commits use `devclinton@users.noreply.github.com`, with no Co-Authored-By or "Generated with" lines.
- UI tests: `node --test putio-sync-api/tests/ui/*.test.mjs`. `cargo test -p putio-sync-api --test ui_js` runs the same tests.
- Run `cargo clean -p <crate>` or prune `target/` after each task. Worktree builds grow to tens of GB.

## Review Focus

1. **A 058 config with `[usage_stats] enabled = true` and a custom endpoint must keep sending after upgrade.** It must not be asked the question, and its endpoint must win over the project default. Test in Task 1: `upgrade_from_058_on_keeps_endpoint`.
2. **The `errors.js` listener must never throw or recurse.** That covers a `fetch` that rejects, `localStorage` that throws (private mode), and an error raised inside its own handler. Test in Task 6: `report_never_throws_when_fetch_and_storage_fail`.
3. **A setting saved as No must survive any later save of another setting.** The config writer must not drop `enabled = false`. Test in Task 1: `answered_no_survives_round_trip`.
4. **A batch with one bad event must still count the good ones,** and still answer 204. Test in Task 4: `mixed_batch_counts_valid_events_only`.
5. **The asset file name comes from a full URL** with query strings and the `/assets/` prefix, and stack lines can come from other origins (extensions). Only a known asset name may come through. Test in Task 6: `file_name_from_url_cases`.

---

### Task 1: Consent state and the default endpoint (FR-001 to FR-005, FR-010)

**Files:**
- Modify: `putio-sync-core/src/usage_stats.rs`, `putio-sync-core/src/config.rs:299` (the `skip_serializing_if`)
- Modify: `putio-sync-api/src/routes/system/usage_stats.rs`, `putio-sync-cli/src/main.rs` (the `usage-stats` commands)
- Test: `putio-sync-core/tests/usage_stats.rs`, `putio-sync-api/tests/usage_stats.rs`

**Interfaces:**
- Produces:
  - `UsageStatsConfig { enabled: Option<bool>, endpoint: Option<String> }`
  - `pub const PROJECT_ENDPOINT: &str = ""`. It stays empty until Task 9.
  - `pub enum Answer { Unanswered, Yes, No }`, serialized lowercase: `"unanswered"`, `"yes"`, `"no"`.
  - `pub fn answer(config: &UsageStatsConfig) -> Answer`. `PUTIO_SYNC_USAGE_STATS` (`1`/`0`) wins. An empty variable counts as unset, and any other value logs a warning once and counts as unset.
  - `pub fn recording(config: &UsageStatsConfig) -> bool`, which is `answer == Yes`.
  - `pub fn endpoint(config: &UsageStatsConfig) -> &str`. It returns `endpoint.unwrap_or(PROJECT_ENDPOINT).trim()`.
  - `pub fn sending(config: &UsageStatsConfig) -> bool`, which is `recording && !endpoint().is_empty()`.
  - `active()` is removed. Every caller uses `sending()`, including `Schedule::due` and `send_now`.
  - `GET /usage-stats` adds `"answer"`. `enabled` stays, as `answer == Yes`. `PUT /usage-stats {enabled}` still takes a bool and stores `Some(enabled)`.

- [ ] **Step 1: Write the failing tests** in `putio-sync-core/tests/usage_stats.rs`:
  - `no_key_is_unanswered`: `answer(&UsageStatsConfig::default()) == Answer::Unanswered`, and `!recording(..)`.
  - `answered_no_survives_round_trip`: build a `Config` with `enabled = Some(false)` and write it with the same serializer as `Config::save`. The TOML contains `[usage_stats]` and `enabled = false`, and parsing it back gives `Answer::No`.
  - `upgrade_from_058_on_keeps_endpoint`: parsing `[usage_stats]\nenabled = true\nendpoint = "https://stats.example/"` gives `Answer::Yes` and `endpoint(..) == "https://stats.example/"`.
  - `empty_endpoint_records_but_does_not_send`: with `enabled = Some(true)` and `endpoint = Some("")`, `recording` is true and `sending` is false.
  - `env_answer_wins`: use the crate's `with_env` helper (see `config.rs` `env_overrides`). Then `[("PUTIO_SYNC_USAGE_STATS","0")]` on a Yes config gives `No`, `"1"` on a default config gives `Yes`, and `"maybe"` gives the config's own answer.
- [ ] **Step 2:** Run `cargo test -p putio-sync-core --test usage_stats`. Expected: FAIL to compile, because `Answer` is not defined.
- [ ] **Step 3: Implement** the interfaces above. `UsageStatsConfig::is_default` stays: both `None` still skips the table, and `Some(false)` is not the default, so it is written. Update `validate` to check `endpoint` only when it is `Some` and non-empty. Then fix every compile error in the API route, the scheduler and the CLI (`show` prints the answer).
- [ ] **Step 4:** Run `cargo test -p putio-sync-core --test usage_stats`, then `cargo test -p putio-sync-api --test usage_stats`. Expected: PASS. In the API tests, assert that `GET /usage-stats` on a fresh config has `"answer":"unanswered"` and `"enabled":false`.
- [ ] **Step 5: Commit** with the CHANGELOG line ("Usage stats now tell 'not asked yet' apart from 'no'; `PUTIO_SYNC_USAGE_STATS=0|1` answers for headless installs.").

### Task 2: The fixed lists and event checking (FR-011 to FR-014)

**Files:**
- Create: `putio-sync-core/src/ui_events.rs`, registered in `putio-sync-core/src/lib.rs`
- Test: `putio-sync-core/tests/ui_events.rs`

**Interfaces:**
- Produces, in `putio_sync_core::ui_events`:
  - `pub const PAGES: &[&str] = &["status","active","queue","putio","files","transfers","search","history","stats","doctor","library","logs","settings","update","news"];`
  - `pub const SECTIONS: &[&str] = &["general","notifications","putio","downloads","rules","integrations","plugins","media-server","network","sign-in","advanced"];`
  - `pub const FEATURES: &[&str] = &["palette_open","tour_start","tour_finish","help_open","guide_open","pick_files","release_search","organise_run","workbench_open","provider_switch","manual_sync","clear_completed","update_check","crash_report_view"];`
  - `pub const ERROR_KINDS: &[&str] = &["load","uncaught","rejection","api"];`
  - `pub const ERROR_NAMES: &[&str] = &["SyntaxError","TypeError","ReferenceError","RangeError","Error","other"];`
  - `pub const ROUTE_GROUPS: &[&str]`: the first path segment of every protected route nested in `putio-sync-api/src/lib.rs` (e.g. `"status"`, `"queue"`, `"settings"`, `"usage-stats"`…), plus `"other"`.
  - `pub enum UiEvent { Page(String), Section(String), Feature(String), Error(ErrorSig) }`
  - `pub struct ErrorSig { pub kind: String, pub name: String, pub file: String, pub line: u32, pub message: Option<String> }`. For `kind == "api"`, `name` is a route group, `file` is `"api.js"` and `line` is the HTTP status (`0` for a network error).
  - `pub fn check(raw: &serde_json::Value, known_files: &[&str]) -> Option<UiEvent>`. It returns `None` for an unknown type, a name outside the lists, or an api status below 500 that is not 0. It also returns `None` for a line over 1_000_000. An unknown error `name` becomes `"other"`, and an unknown `file` becomes `"other"`. The `message` is cut to 500 characters.
  - `pub fn usage_bucket(n: u64) -> &'static str` returns `"0"`, `"1-5"` or `"6+"`. `pub fn error_count_bucket(n: u64) -> &'static str` returns `"1"`, `"2-10"` or `"11+"`.
- Consumes: nothing.

- [ ] **Step 1: Write the failing tests**:
  - `pages_and_features_pass`: `check(&json!({"type":"page","name":"settings"}), &[])` returns `Some(UiEvent::Page("settings".into()))`.
  - `unknown_names_are_dropped`: the page `"login"`, the page `"settings?x=1"`, the section `"secret"` and the type `"click"` each return `None`.
  - `error_fields_are_normalised`: `{"type":"error","kind":"load","name":"WeirdError","file":"evil.js","line":42,"message":"x".repeat(900)}` with `known_files = &["provider.js"]` gives the name `"other"`, the file `"other"`, the line `42`, and a message of 500 characters.
  - `api_errors_keep_5xx_and_network_only`: the status 404 returns `None`, while 502 and 0 return `Some`.
  - `bucket_edges`: `usage_bucket` of 0, 1, 5 and 6 gives `"0"`, `"1-5"`, `"1-5"` and `"6+"`. `error_count_bucket` of 1, 2, 10 and 11 gives `"1"`, `"2-10"`, `"2-10"` and `"11+"`.
- [ ] **Step 2:** Run `cargo test -p putio-sync-core --test ui_events`. Expected: FAIL (the module is missing).
- [ ] **Step 3: Implement** `ui_events.rs` as specified.
- [ ] **Step 4:** Run the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `[skip changelog]`.

### Task 3: Daily counts in the database and the metrics families (FR-015, FR-016)

**Files:**
- Modify: `putio-sync-db/src/schema.rs` (`CREATE_UI_USAGE_TABLE`), `putio-sync-db/src/lib.rs` (the migrate list, after the update checker table, and `pub fn ui_usage(&self)`)
- Create: `putio-sync-db/src/ui_usage.rs`
- Create: `putio-sync-telemetry/src/ui.rs`. Modify `putio-sync-telemetry/src/lib.rs` (fields, `new`, registry, zero-init) and `specs/003-telemetry-prometheus/contracts/metrics.md`.
- Test: `putio-sync-db/tests/ui_usage.rs`, `putio-sync-telemetry/tests/contract.rs`

**Interfaces:**
- Produces:
  - Table `ui_usage(day TEXT, kind TEXT, name TEXT, file TEXT, line INTEGER, version TEXT, count INTEGER NOT NULL, PRIMARY KEY(day,kind,name,file,line,version))`. Here `kind` is `page`, `section`, `feature` or an error kind. Usage rows have `file = ''` and `line = 0`.
  - `pub struct UsageKey { pub kind: String, pub name: String, pub file: String, pub line: u32, pub version: String }`
  - `UiUsageRepository`:
    - `add(&self, day: &str, key: &UsageKey, n: u64)` upserts `count += n`.
    - `totals_since(&self, day: &str) -> DbResult<Vec<(UsageKey, u64)>>` sums over days `>= day`.
    - `prune_before(&self, day: &str)`
    - `clear(&self)`
  - Days are `YYYY-MM-DD` in UTC.
  - `putio_sync_telemetry::ui`:
    - `ui_page_view(page)`, `ui_section_saved(section)`, `ui_feature_used(feature)`, `ui_error(kind, file)` on the global instance.
    - `Telemetry::reset_ui(&self)` sets all four families to zero.
    - The families are `putio_sync_ui_page_views_total{page}`, `putio_sync_ui_settings_saved_total{section}`, `putio_sync_ui_features_used_total{feature}` and `putio_sync_ui_errors_total{kind,file}`. The `file` label is kept off zero-init.
- Consumes: the lists from Task 2 (`PAGES`, `SECTIONS`, `FEATURES`, `ERROR_KINDS`) for the label sets and zero-init.

- [ ] **Step 1: Write the failing tests**:
  - `add_sums_and_totals_window`: `add` on day 1 with n=2, then on day 2 with n=3 for the same key. `totals_since(day2)` gives `3`, and `totals_since(day1)` gives `5`.
  - `prune_and_clear`: `prune_before(day2)` drops day 1, and `clear` leaves `totals_since("0000-00-00")` empty.
  - In `contract.rs`: the four family names appear in the scrape with zero-initialised `page`, `section` and `feature` labels, and the contract doc lists them (follow the existing contract test's pattern).
- [ ] **Step 2:** Run `cargo test -p putio-sync-db --test ui_usage` and `cargo test -p putio-sync-telemetry --test contract`. Expected: FAIL.
- [ ] **Step 3: Implement** the table, repository and metrics as above. Follow `whats_new.rs` and `update.rs` for style.
- [ ] **Step 4:** Run the same commands. Expected: PASS.
- [ ] **Step 5: Commit** with `[skip changelog]`.

### Task 4: `POST /ui-events` (FR-003, FR-017, FR-024, FR-025)

**Files:**
- Create: `putio-sync-api/src/routes/system/ui_events.rs`, registered in `routes/system/mod.rs` and nested at `/ui-events` beside `/usage-stats` in `putio-sync-api/src/lib.rs`
- Modify: `putio-sync-api/src/ui.rs` to add `pub fn js_asset_names() -> Vec<&'static str>` (every `ASSETS` path ending in `.js`, without the `i18n/` entries)
- Modify: `putio-sync-api/src/routes/system/usage_stats.rs`, so that a `PUT` that changes the answer to No calls `ui_usage().clear()` and `reset_ui()`
- Test: `putio-sync-api/tests/ui_events.rs`

**Interfaces:**
- Consumes:
  - `ui_events::check` and the lists (Task 2)
  - `UiUsageRepository::add` and `prune_before` (Task 3)
  - the telemetry functions (Task 3)
  - `usage_stats::recording` (Task 1)
- Produces:
  - `POST /ui-events` with the body `{"events":[...]}`, at most 8192 bytes and 20 events. Anything over either limit gets 413. Otherwise the answer is always 204.
  - Per accepted event: one telemetry call, `add(today, key, 1)`, and, for errors, `tracing::warn!(target: "putio_sync::ui", kind, file, line, "{message}")` (the log ring redacts it).
  - `prune_before(today - 8 days)` runs at most once a day.
  - The rate limit is 60 counted events per minute per caller. The key is the Tailscale `Identity` login when that extension is present, otherwise one shared key. It is an in-memory fixed window.

- [ ] **Step 1: Write the failing tests** with the `TestApp` helpers:
  - `unanswered_counts_nothing`: on a default config, POST a page event, get 204, and both `totals_since` and the metrics show zero.
  - `yes_counts_page_and_error`: set `enabled = Some(true)` and POST `[{"type":"page","name":"settings"},{"type":"error","kind":"load","name":"SyntaxError","file":"provider.js","line":42,"message":"Unexpected token"}]`. That gives 204, `putio_sync_ui_page_views_total{page="settings"} 1`, `putio_sync_ui_errors_total{kind="load",file="provider.js"} 1`, and a log ring line containing `provider.js` and `42`.
  - `mixed_batch_counts_valid_events_only`: one valid page event and one `{"type":"page","name":"login"}`. That gives 204 and exactly 1 counted.
  - `oversized_batch_is_refused`: 21 events give 413.
  - `rate_limit_caps_at_60_per_minute`: 4 batches of 20 count 60.
  - `answer_no_clears_counts`: count some events, `PUT /usage-stats {"enabled":false}`, and the counts are 0.
  - `requires_auth`: no token gives 401.
- [ ] **Step 2:** Run `cargo test -p putio-sync-api --test ui_events`. Expected: FAIL (404 route).
- [ ] **Step 3: Implement** the route and `js_asset_names` as specified.
- [ ] **Step 4:** Run the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `[skip changelog]` (nothing is visible yet).

### Task 5: Doctor check (FR-018)

**Files:**
- Create: `putio-sync-doctor/src/checks/ui_errors.rs`
- Modify: `putio-sync-doctor/src/checks/mod.rs` (dispatch), `putio-sync-doctor/src/report.rs` (a `UiErrors` id `"ui_errors"`, area `Local`, title `"Web UI errors"`)
- Test: unit tests in `ui_errors.rs`, like `crashes.rs`'s `finding`

**Interfaces:**
- Consumes: `UiUsageRepository::totals_since` (Task 3) and `ctx.db`.
- Produces: `pub(crate) fn finding(rows: &[(UsageKey, u64)], version: &str) -> Finding`.
  - It warns when a `load` row for `version` exists, with one item per `file:line`.
  - Other error kinds for that version are listed at `Status::Ok` with counts.
  - When there is no database, it is skipped. When the answer is not Yes, it is skipped with "Usage and error reports are off."

- [ ] **Step 1: Write the failing tests**:
  - `load_error_on_running_version_warns`: the status is `Warning`, and an item text contains `provider.js:42`.
  - `old_version_load_error_is_ignored`: the status is `Ok`.
  - `other_kinds_are_listed_not_warned`.
- [ ] **Step 2:** Run `cargo test -p putio-sync-doctor ui_errors`. Expected: FAIL.
- [ ] **Step 3: Implement.** Wording: "The web UI failed to load a script {n} time(s) in the last 7 days." Suggestion: "Reload the page. If it keeps happening, report it on GitHub with the file and line below." Wrap both in `msg!`.
- [ ] **Step 4:** Run the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `[skip changelog]`.

### Task 6: The browser side (FR-020 to FR-023)

**Files:**
- Create: `putio-sync-api/ui/errors.js` (a classic script). Add it to `ASSETS` in `putio-sync-api/src/ui.rs`, and to `putio-sync-api/ui/index.html` right after `theme.js`.
- Modify:
  - `putio-sync-api/ui/app.js` (`route()`: report `page` after `mount`, for names in the page list)
  - `putio-sync-api/ui/api.js` (`request`: report `api` errors for status ≥ 500 or 0)
  - `putio-sync-api/ui/settings/form.js:226` (after a successful `put`, report `section` with the current section id)
  - the feature call sites: `palette.js` (open), `tour.js` (start and finish), `settings/help.js` (open), `guides.js` (link), `pick_dialog.js` (open), `pages/search.js` (run), `organise.js` (run), `workbench.js` (open), `provider.js` (switch), the sync, clear-completed and update-check actions in `palette.js` and the status page, and `crash.js` (`crashNotice` shown)
- Test: `putio-sync-api/tests/ui/errors.test.mjs`

**Interfaces:**
- Produces:
  - `globalThis.putioReport(event)`, which never throws. `event` is `{type:"page"|"section"|"feature", name}` or `{type:"error", kind, name, file, line, message}`.
  - Inside `errors.js`, testable through `globalThis.__putioReportTest` (set only when `globalThis.__putioReportTesting` is true before the script runs):
    - `fileName(url: string, origin: string) -> string | null`: the asset name for a same-origin `/assets/<name>.js` URL, ignoring the query and hash, otherwise `null`.
    - `signature(e) -> string` for de-duplication.
    - `queue` (array)
    - `flush() -> Promise<void>`
- Behaviour:
  - It sends when 10 events are queued, after 30 s, or on `visibilitychange` to hidden, using `fetch("/ui-events", {method:"POST", keepalive:true, headers, body})`.
  - Headers: `Authorization: Bearer <localStorage["putio-sync.token"]>` when one is stored. Otherwise `X-CSRF-Token` from `(await fetch("/auth/status")).json().user.csrf`, fetched once and cached.
  - A 401 keeps the queue, capped at 20, for the next try in the same page load. Any other failure drops the batch.
  - Repeats of the same error signature within a page load are dropped.
  - The `error` listener runs in the capture phase. A script or link element target with no `error` object is a `load` error, with `file` from `fileName(target.src)` and the name `"Error"`. A `SyntaxError` from a module is a `load` error. Everything else is `uncaught`.
- Consumes: `POST /ui-events` (Task 4).

- [ ] **Step 1: Write the failing tests.** Load the file with `node:vm` into a sandbox that has a fake `window`/`globalThis` (`addEventListener` recording handlers, `document`, `localStorage`, `fetch`, `setTimeout`, `location.origin`) and `__putioReportTesting = true`:
  - `file_name_from_url_cases`:
    - `fileName("https://nas:8080/assets/provider.js?v=3#x","https://nas:8080")` gives `"provider.js"`.
    - The same path on another origin gives `null`.
    - `chrome-extension://abc/x.js` gives `null`.
    - `/assets/i18n/fr.json` gives `null`.
  - `syntax_error_is_reported_as_load`: fire the recorded `error` handler with `{error: new SyntaxError("x"), filename: ".../assets/provider.js", lineno: 42}`, then `flush()`. One fetch to `/ui-events` whose body has `{type:"error",kind:"load",name:"SyntaxError",file:"provider.js",line:42}`.
  - `script_load_failure_is_load`: an event whose target is `{tagName:"SCRIPT", src:".../assets/plugins.js"}` gives `kind:"load"`, `file:"plugins.js"`.
  - `duplicates_are_dropped`: the same error twice gives one event.
  - `batches_at_ten`: 10 feature reports give exactly one fetch without waiting.
  - `report_never_throws_when_fetch_and_storage_fail`: `fetch` rejects and `localStorage.getItem` throws. `putioReport(...)` and `flush()` complete, and no unhandled rejection is recorded.
  - `uses_bearer_token_when_stored`: the request has `Authorization: Bearer t`.
- [ ] **Step 2:** Run `node --test putio-sync-api/tests/ui/errors.test.mjs`. Expected: FAIL (the file is missing).
- [ ] **Step 3: Implement** `errors.js` as specified. Add it to `ASSETS` and `index.html`, then add the call sites. Each one is `globalThis.putioReport?.({type:"feature", name:"..."})` with a name from Task 2's `FEATURES`.
- [ ] **Step 4:** Run `node --test putio-sync-api/tests/ui/*.test.mjs` and `cargo test -p putio-sync-api --test ui_assets`. Expected: PASS, including the 512 KB budget, no inline script, and `every_referenced_asset_resolves`.
- [ ] **Step 5: Add `feature_names_match_server_list`** to `putio-sync-api/tests/ui_events.rs`. It scans every `ui/**/*.js` file for `name:"<x>"` in `putioReport` calls of type feature and asserts each `<x>` is in `FEATURES`. Run it and expect PASS.
- [ ] **Step 6: Commit** with `[skip changelog]` (nothing is sent until someone answers Yes).

### Task 7: Asking, and the Settings card (FR-006 to FR-009)

**Files:**
- Modify: `putio-sync-api/ui/usage_stats.js` (rename the card, show the answer including "Not answered yet", and keep the JSON and Reset id)
- Create: `putio-sync-api/ui/consent.js`, with `consentCard(onAnswer)`, `checkConsent()` and `reviewLine(state)`
- Modify:
  - `putio-sync-api/ui/app.js` (call `checkConsent()` once per page load after the crash check, like `crashChecked`)
  - `putio-sync-api/ui/pages/setup.js` (`reviewStep`: add `reviewLine` above the nav; `startSyncing`: `PUT /setup/usage-stats` before `/setup/finish`)
  - `putio-sync-api/src/setup.rs`, `putio-sync-api/src/routes/setup.rs` (`GET /setup/usage-stats` returns `{payload}`; `PUT /setup/usage-stats {enabled}`)
  - `putio-sync-api/ui/index.html` (a `<div id="consent">` after `#crash`)
  - `putio-sync-api/ui/i18n/en.json`
- Test: `putio-sync-api/tests/ui/consent.test.mjs`, `putio-sync-api/tests/setup_usage_stats.rs`

**Interfaces:**
- Consumes:
  - `GET`/`PUT /usage-stats` with `answer` (Task 1)
  - the shared text constant below
- Produces:
  - `export const CONSENT_TEXT = "Records which pages and features are used, and UI errors, on this server, and sends a small anonymous summary to the project once a day."` in `consent.js`
  - `export function consentState(view) -> "ask" | "done"`, which returns `"ask"` only when `view.answer === "unanswered"`

- [ ] **Step 1: Write the failing tests**:
  - `consent.test.mjs`:
    - `consentState({answer:"unanswered"}) === "ask"`, and `"yes"`/`"no"` give `"done"`.
    - `reviewLine` returns a checkbox that is checked by default (test with the same fake `h` the other UI tests use, or by exporting a pure `reviewDefaults() -> {checked:true}`).
  - `setup_usage_stats.rs`:
    - `PUT /setup/usage-stats {"enabled":false}` during setup saves `enabled = false` to the config file.
    - `GET /setup/usage-stats` returns a payload with `schema` set.
- [ ] **Step 2:** Run `node --test putio-sync-api/tests/ui/consent.test.mjs` and `cargo test -p putio-sync-api --test setup_usage_stats`. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - The card has **Yes, help improve** (`btn-primary`) and **No thanks**. Each calls `PUT /usage-stats` and clears the slot. "See exactly what is sent" opens a `<details>` with the JSON in a `<pre>` via `textContent`.
  - Closing the card without a choice saves nothing.
  - The Settings card title is "Usage and error reports". The checkbox label is "Help improve putio-sync", followed by `CONSENT_TEXT`.
- [ ] **Step 4:** Run the same commands, then `node --test putio-sync-api/tests/ui/*.test.mjs` and `cargo test -p putio-sync-api --test ui_assets --test ui_i18n`. Expected: PASS.
- [ ] **Step 5: Manual check** with the `run` skill. Start the server with a fresh config, finish setup with the box ticked, open Settings, and confirm `/metrics` shows `putio_sync_ui_page_views_total{page="settings"} 1`. Then rename an asset in `index.html` to break it, reload, and confirm the Doctor shows the Web UI errors warning. Revert the rename afterwards.
- [ ] **Step 6: Commit** with the CHANGELOG line ("The web UI asks once whether to help improve putio-sync … Settings › Advanced › Usage and error reports changes it.").

### Task 8: Ping schema 2 and the receiver (FR-019)

**Files:**
- Modify:
  - `putio-sync-core/src/usage_stats.rs` (`SCHEMA = 2`; `Inputs.ui: UiCounts`; `Payload.ui: UiSummary`)
  - `putio-sync-api/src/routes/system/usage_stats.rs` (`inputs()` fills `ui` from `totals_since(today - 6 days)`)
  - `packaging/usage-stats-worker/validate.js`, `packaging/usage-stats-worker/README.md`
- Test: `putio-sync-core/tests/usage_stats.rs`, `putio-sync-api/tests/ui/usage_worker.test.mjs`

**Interfaces:**
- Consumes: `UsageKey` and `totals_since` (Task 3), the lists and buckets (Task 2).
- Produces:
  - `pub struct UiCounts { pub usage: Vec<(String /*kind*/, String /*name*/, u64)>, pub errors: Vec<(ErrorKey, u64)> }`, where `ErrorKey { kind, name, file, line }` holds rows for the running version only.
  - `pub struct UiSummary { pages: BTreeMap<String,String>, sections: BTreeMap<String,String>, features: BTreeMap<String,String>, errors: Vec<UiErrorOut> }`. Every listed name is present with its `usage_bucket`.
  - `UiErrorOut { kind, name, file, line, count }`, where `count` is `error_count_bucket`. There are at most 20, sorted by count descending, then kind, file and line.
  - In the worker:
    - `validate` accepts `schema` 1 (unchanged) or 2.
    - For schema 2 the top keys gain `"ui"`, and every map key must be in the worker's copy of the lists with a value in the bucket list.
    - An error's `file` must match `/^([a-z0-9_]+\.js|other)$/`, `line` must be an integer from 0 to 1000000, and `kind` and `name` must be in the lists.
    - New tally pairs: `["page", "<name>:<bucket>"]` (and the same for sections and features) for non-zero buckets, and `["error", "<kind>:<name>:<file>:<line>"]`.

- [ ] **Step 1: Write the failing tests**:
  - Core, `payload_v2_has_every_listed_name`: `payload(..).ui.pages.len() == PAGES.len()`, and with no counts every value is `"0"`.
  - Core, `payload_errors_capped_and_bucketed`: 25 distinct error keys give 20 entries, and a count of 11 gives `"11+"`.
  - Core, `payload_has_no_message`: the serialized JSON does not contain the message text that was stored in the log.
  - Worker: a valid schema 2 payload passes, and its counts include `["page","settings:1-5"]`.
  - Worker: a schema 2 payload whose error `file` is `"../x"` fails with `"ui"`, and a schema 1 payload still passes.
- [ ] **Step 2:** Run `cargo test -p putio-sync-core --test usage_stats` and `node --test putio-sync-api/tests/ui/usage_worker.test.mjs`. Expected: FAIL.
- [ ] **Step 3: Implement** as specified. Keep the worker's lists in one block marked `// keep in step with putio-sync-core/src/ui_events.rs`.
- [ ] **Step 4:** Run the same commands, plus `cargo test -p putio-sync-api --test usage_stats`. Expected: PASS.
- [ ] **Step 5: Commit** with the CHANGELOG line ("The daily usage summary (schema 2) adds which pages, settings and features were used in the last 7 days and UI error signatures, as rough buckets. Never messages, addresses or paths.").

### Task 9: Turn on the project receiver (FR-004), after the owner deploys it

The owner deploys the Worker and gives the address. **Stop and ask for it.** Do not guess an address.

**Files:**
- Modify:
  - `putio-sync-core/src/usage_stats.rs` (`PROJECT_ENDPOINT`)
  - `site/book/src/privacy.md` ("What leaves your machine")
  - `README.md` if it repeats the privacy line
  - `config.example.toml` (`[usage_stats]` comments)
  - `CHANGELOG.md`, `ROADMAP.md` (mark 072 done)
- Test: `putio-sync-core/tests/usage_stats.rs`

- [ ] **Step 1: Write the failing test** `project_endpoint_is_https_and_valid`: `PROJECT_ENDPOINT` starts with `https://`, and `UsageStatsConfig { enabled: Some(true), endpoint: None }.validate()` is `Ok`, and `sending(..)` is true.
- [ ] **Step 2:** Run `cargo test -p putio-sync-core --test usage_stats`. Expected: FAIL (the endpoint is empty).
- [ ] **Step 3: Set `PROJECT_ENDPOINT`** to the owner's address and update the docs. The privacy page says: nothing is sent unless you said yes, exactly what is sent, how to say no (`PUTIO_SYNC_USAGE_STATS=0`, Settings, `putio-sync usage-stats disable`), and that `endpoint = ""` keeps the counts local.
- [ ] **Step 4:** Run `cargo test -p putio-sync-core --test usage_stats` and `cargo test --workspace`. Expected: PASS.
- [ ] **Step 5: Commit** with the CHANGELOG line ("Usage and error reports, if you said yes, now reach the project's receiver once a day…").

## Spec coverage

| FR | Task |
|---|---|
| 001–005 | 1 (004's address: 9) |
| 006–009 | 7 |
| 010 | 1 |
| 011–014 | 2 (call sites: 6) |
| 015–016 | 3 |
| 017, 024, 025 | 4 |
| 018 | 5 |
| 019 | 8 |
| 020–023 | 6 |
