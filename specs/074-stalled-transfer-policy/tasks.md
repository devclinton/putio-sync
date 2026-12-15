# Tasks: Stalled-transfer policy (074)

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md) (R1–R10),
[data-model.md](data-model.md), [contracts/interfaces.md](contracts/interfaces.md),
[quickstart.md](quickstart.md)

**Tests**: required. Constitution III says behaviour changes start with a failing test.
Every test task below is written first and must fail before its implementation task.

**PRs** (see the Delivery section in plan.md):

| PR | Phases |
|---|---|
| PR 1 | Phases 1–3 (saved stall record, US2) |
| PR 2 | Phases 4–7 (policy, US1, US3, US5) |
| PR 3 | Phases 8–10 (saying why, US4, US6, polish) |

Each PR passes `make ci` on its own and has its own CHANGELOG entry.

**Disk**: build only the crates a task touches (`cargo test -p <crate>`). Run `cargo clean`
after each PR is verified, and check `df -h /` before any full `make ci`, which needs about
60 GB.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1–US6 from spec.md

---

## Phase 1: Setup

- [X] T001 On `feat/074-stalled-transfer-policy`, commit the spec folder
  `specs/074-stalled-transfer-policy/` as `docs: 074 stalled-transfer policy spec and plan`
  (no `[skip changelog]`: it would skip the check for the whole PR range). Check `df -h /`, confirm `make ci` is green on the untouched branch,
  then run `cargo clean`.

---

## Phase 2: Foundational for PR 1 (blocks US2)

- [X] T002 [P] Write the failing tests in `putio-sync-db/tests/transfer_stalls.rs`:
  - Upsert, then read back every column of `transfer_stalls`.
  - Delete by id.
  - `readds` is carried to a new id.
  - The table is created on an existing database by `migrate()`.
  - A `transfer_id` of `rd:abc` round-trips as text.
- [X] T003 Add `CREATE_TRANSFER_STALLS_TABLE` to `putio-sync-db/src/schema.rs`, with these
  columns verbatim:

  | Column | Definition |
  |---|---|
  | `transfer_id` | INT PRIMARY KEY NOT NULL (069 convention) |
  | `hash` | TEXT NULL |
  | `downloaded` | INTEGER NOT NULL |
  | `changed_at` | INTEGER NOT NULL |
  | `stalled` | INTEGER NOT NULL DEFAULT 0 |
  | `reason` | TEXT NULL |
  | `readds` | INTEGER NOT NULL DEFAULT 0 |
  | `keep_waiting` | INTEGER NOT NULL DEFAULT 0 |
  | `action` | TEXT NULL |
  | `acted_at` | INTEGER NULL |

  Run it in `migrate()` in `putio-sync-db/src/lib.rs`, the way `CREATE_PROVIDER_TORRENTS_TABLE`
  is run.
- [X] T004 Create `putio-sync-db/src/stalls.rs`:
  - A `StallRow` struct mirroring the columns.
  - A `StallsRepository<'a>` with `all()`, `by_hash(&str)`, `upsert(&StallRow)`, `delete(&RemoteId)`,
    `set_keep_waiting(&RemoteId, bool)` and `record_action(&RemoteId, &str, i64)`.
  - Expose it as `db.stalls()` from `putio-sync-db/src/lib.rs`.
  - Make T002 pass.

---

## Phase 3: User Story 2 – The stall clock survives a restart (P1) 🎯 PR 1

**Goal**: stall age, reason and "announced" state survive a daemon restart.

**Independent test**: freeze a transfer, let it stall, restart the daemon, and check that
`since` is unchanged and no second `transfer.stuck` event or "Transfer stalled" line
appears.

- [X] T005 [P] [US2] Write the failing unit tests in `putio-sync-core/src/stall.rs` (tests
  module):
  - `restore` seeds `since`, `reason` and the announced state, so `first_report` is false
    for a restored stall and no `transfer.stuck` is sent again.
  - `drain_changes` yields the new, cleared and stalled rows once, and yields nothing when
    an `observe` changed nothing.
  - A transfer missing from the list yields a delete.
  - The hash is taken from the magnet's btih, in lower case.
- [X] T006 [US2] Implement the tracker side in `putio-sync-core/src/stall.rs`:
  - A core-side `StallRow` (core cannot see db) with the same fields as T003.
  - `StallTracker::restore(Vec<StallRow>)`.
  - `drain_changes() -> Vec<StallChange>` (`Upsert(StallRow)` or `Delete(RemoteId)`).
  - Each `Record` gains `hash`, `readds`, `keep_waiting`, `action` and `acted_at`.
  - Make T005 pass. Bytes moving clears `reason`, `action` and `acted_at` but keeps
    `keep_waiting`, which ends only when the row is deleted (FR-010; see the lifecycle in
    data-model.md). Add a T005 case for this.
- [X] T007 [US2] Write the failing daemon test in `putio-sync-daemon/tests/stall_persist.rs`:
  - Use the 069 stand-in provider with a frozen transfer and a temp database.
  - Run one stall check past the threshold, build a new daemon on the same database, run
    one check, and assert that `since` is unchanged and the tracker reports no new stall.
  - A stale snapshot writes no rows. (Covered by the loop: a stale snapshot `continue`s
    before observe and save, so there is nothing to drain. Not a separate test.)
- [X] T008 [US2] Map the conversion between `putio_sync_db::stalls::StallRow` and
  `putio_sync_core::stall::StallRow` in `putio-sync-daemon/src/daemon.rs`, a private helper
  with unit tests.
- [X] T009 [US2] Wire persistence into `putio-sync-daemon/src/daemon.rs`, using the T008
  helper:
  - At start, before spawning `run_stall_loop`, load `db.stalls().all()` into
    `stall_tracker.restore`.
  - After each `observe_stalls` on a fresh list, write `tracker.drain_changes()` through
    `db.stalls()`. A write error logs a WARN and keeps the in-memory state.
  - When no database is configured, nothing changes.
  - Make T007 pass.
- [ ] T010 [US2] Add a CHANGELOG line under Unreleased in `CHANGELOG.md`: "A stalled
  transfer's age now survives a restart (074)". Run `make ci`, open the PR 1 draft for the
  owner, then run `cargo clean`.

**Checkpoint**: PR 1 complete. The only visible change is that ages survive a restart and
there is no repeated stall line after one.

---

## Phase 4: Foundational for PR 2 (blocks US1, US3 and US5)

- [X] T011 [P] Write the failing tests in `putio-sync-core/tests/config_reload.rs` and the
  config tests module in `putio-sync-core/src/config.rs`:
  - `transfers.give_up_after_days` defaults to 7 and accepts "0 (off) or 1–365".
  - `transfers.stalled_action` defaults to `notify` and accepts `notify`, `readd` or
    `cancel`.
  - `transfers.max_readds` defaults to 1 and accepts 0–5.
  - `arr.categories.<name>.stalled` defaults to `hand_back` and accepts `hand_back` or
    `notify`.
  - An out-of-range value is refused with a plain message.
  - A change reaches the daemon without a restart.
- [X] T012 Add the fields to `TransfersConfig` and `ArrCategory` in
  `putio-sync-core/src/config.rs`, with the `StalledAction` and `ArrStalled` enums
  (serde lowercase/snake_case) and validation, and make T011 pass. Document all four keys
  with their defaults in `config.example.toml`, and check that
  `putio-sync-core/tests/config_reference.rs` and `docs_toml.rs` still pass. Regenerate the
  config reference if a test says to.
- [X] T013 [P] Write the failing unit tests for `decide` in `putio-sync-core/src/stall.rs`.
  Cover every row:
  - Not stalled.
  - Policy off (`give_up_after_days = 0`).
  - Keep waiting gives `Exempt`.
  - Before give-up gives `Wait { action, at }`, where `at = changed_at + give_up_after`
    (the clock counts from when bytes last moved, not from the threshold): stalled 3 d
    with a 7-day give-up gives `at` 4 d from now.
  - At or after give-up gives `Act`.
  - Already acted gives `Done`.
  - An arr owner with `hand_back` gives `HandBackToArr`; with `notify` it gives `Notify`.
  - Re-add without `Feature::Readd` falls back to `Notify` with `fallback = provider_cannot`.
  - Re-add without a hash falls back with `fallback = no_magnet`.
  - `readds >= max_readds` falls back with `fallback = max_readds`.
  - Cancel on a provider without cancel falls back to `Notify`.
- [X] T014 Implement `StallPolicy`, `Action`, `Decision`, `Fallback`, `Owner`, the
  `StalledOwner` trait (`owner(&RemoteId) -> Option<Owner>` and `give_up(&RemoteId,
  &str) -> BoxFuture<Result<(), String>>`) and `decide(...)` in
  `putio-sync-core/src/stall.rs`, and make T013 pass. Add
  `StallPolicy::from(&TransfersConfig)`.
- [X] T015 [P] Write the failing tests in `putio-sync-client/src/provider.rs` and
  `putio-sync-client/src/realdebrid.rs` tests:
  - `Feature::Readd` is in `Feature::ALL` and in `Capabilities` (yes for Put.io and
    Real-Debrid).
  - The default `Provider::readd` answers `NotAvailable`.
  - Put.io `readd`, against wiremock, cancels and then adds from the magnet into the same
    `save_parent_id`.
  - Real-Debrid `readd` on a *downloading* torrent deletes it and adds it again from the
    hash.
  - Real-Debrid `retry` still refuses a torrent that has not failed.
  - The multi-provider wrapper in `putio-sync-client/src/providers.rs` routes `readd` by
    owner.
- [X] T016 Implement `Feature::Readd` and `Provider::readd(id) -> ClientResult<Readded>`
  (`Readded { old_id: RemoteId, transfer: Transfer }`) in
  `putio-sync-client/src/provider.rs`:
  - Put.io wraps `PutioApiClient::readd_transfer` (`putio-sync-client/src/transfers.rs`).
    `ReaddError::NoMagnet` maps to `ClientError::Refused`.
  - Real-Debrid: move the delete-and-add-again body of `retry` into a private
    `readd_from_hash`, used by both `retry` (which keeps its "failed only" check) and
    `readd`.
  - The wrapper in `putio-sync-client/src/providers.rs` routes by owner.
  - Make T015 pass.
- [X] T017 [P] Add `transfer.given_up` to `putio-sync-core/src/events.rs`:
  - `EventType::TransferGivenUp`, `Payload::TransferGivenUp(TransferGivenUp)` with the
    fields in contracts/interfaces.md, and the name `"transfer.given_up"`.
  - Document it in `EVENTS.md`, keeping `putio-sync-core/tests/events_doc.rs` passing.
  - Add its message in `putio-sync-notify/src/message.rs` (title, item name and text by
    action), with a unit test.
- [X] T018 [P] Add the counter `putio_sync_transfers_given_up_total{action}` in
  `putio-sync-telemetry/src/transfers.rs`, with `action` limited to `arr_failed`,
  `readded`, `cancelled`, `notified` and `failed`, plus `transfers::given_up(action)`. Add
  a test that the label set is bounded.

---

## Phase 5: User Story 1 – A stalled arr grab is handed back (P1) 🎯 PR 2

**Goal**: past give-up, an arr-owned transfer is cancelled, its item is failed with the
stall reason, and the release is blocklisted.

**Independent test**: use a stand-in provider and a stand-in Sonarr. Freeze an arr item's
transfer and move time past the threshold and the give-up time. The transfer is
cancelled, the item `failed` with "stalled … for 7 d", and Sonarr receives the blocklist
call.

- [X] T019 [P] [US1] Write the failing tests in `putio-sync-arr/tests/service.rs`:
  - `owner` returns the category for an item's `transfer_id` and `None` otherwise.
  - `give_up` sets the item `failed` with the message.
  - It sets blocklist `pending` when the category has a blocklist server and `none`
    otherwise.
  - It cancels the transfer on the provider.
  - When the provider cancel fails, the item is still failed and the error is returned.
  - An unreachable arr leaves blocklist `pending` for the existing blocklist pass.
- [X] T020 [US1] Implement `StalledOwner for ArrService` in
  `putio-sync-arr/src/service.rs`, reusing `db.arr().set_state(.., ArrState::Failed, ..,
  blocklist)`, `blocklist_server(category)` and the cancel used by `remove`. Make T019
  pass.
- [X] T021 [US1] Write the failing daemon test in `putio-sync-daemon/tests/stall_policy.rs`:
  - Use a fake `StalledOwner` that owns transfer A in category `tv`.
  - With A stalled past give-up, one check calls `give_up` once.
  - The row records `action = arr_failed`.
  - One `transfer.given_up{action=arr_failed, arr_category=tv}` is sent and the counter
    rises.
  - A second check does nothing.
  - With `[arr.categories.tv] stalled = "notify"`, nothing is cancelled and the action is
    `notified`.
- [X] T022 [US1] Add the policy step to `run_stall_loop` in
  `putio-sync-daemon/src/daemon.rs`:
  - Build `StallPolicy` from the live config at the start of every check, so a change
    applies without a restart (FR-011).
  - Only after `observe_stalls` on a fresh list (never on a stale snapshot, FR-003), for
    each stalled record call `stall::decide` with `StallPolicy`, `owner.owner(id)`, the
    category's `ArrStalled` and the provider's `capabilities()`.
  - For `Act`, run the action. Actions run one at a time, at most one per transfer per
    check.
  - Record it with `tracker.record_action`, persist it, emit `transfer.given_up`, bump the
    counter, and log WARN `Stalled transfer given up` with the fields in
    contracts/interfaces.md.
  - A definite refusal logs WARN `Stalled transfer: action failed`, records
    `failed:<kind>`, sends the event with the attempted `action` and `error`, and counts
    `failed`.
  - A network or timeout error (`ClientError` transport kinds) records nothing, sends no
    event and logs at DEBUG, so the next fresh check retries (spec edge case "provider
    unreachable").
  - The daemon takes the owner through `Daemon::with_stalled_owner(Arc<dyn StalledOwner>)`.
  - Make T021 pass.
- [X] T023 [US1] Wire `ArrService` as the `StalledOwner` in
  `putio-sync-cli/src/commands/daemon.rs`, next to where `set_gate` and
  `with_stall_tracker` are wired. When arr is disabled, no owner is passed and every
  transfer is non-arr.

**Checkpoint**: arr grabs are handed back. With the default `stalled_action = "notify"`,
nothing else is cancelled.

---

## Phase 6: User Story 3 – Re-add, cancel or notify other transfers (P2) PR 2

**Goal**: non-arr transfers follow `stalled_action`.

**Independent test**: with `stalled_action = "readd"` and `max_readds = 1`, a frozen
transfer is re-added once. When the new transfer freezes, it only gets a notification.

- [X] T024 [P] [US3] Extend `putio-sync-daemon/tests/stall_policy.rs` with failing cases:
  - `readd`: cancelled and added once. The new id's row has `readds = 1` and is not
    stalled. The event has `new_transfer_id`. When the new transfer freezes past give-up,
    the action is `notified` with `fallback = max_readds`.
  - `readd` with no magnet: nothing is cancelled, `notified`, `fallback = no_magnet`.
  - `readd` where the add fails after the cancel: `failed:readd`, and the error carries the
    magnet.
  - `cancel`: `cancel_transfers` is called once and the action is `cancelled`.
  - A provider without `Feature::Readd`: `notified`, `fallback = provider_cannot`.
  - `notify`: no provider write, one event, and no second event on the next check.
  - `give_up_after_days = 0`: no action, detection only.
  - A stale snapshot while an action is due: no action, no event, no row change; the next
    fresh check acts (FR-003).
  - A network error on the cancel: nothing recorded, no event; the next check retries and
    succeeds.
- [X] T025 [US3] Implement the re-add, cancel and notify arms in
  `putio-sync-daemon/src/daemon.rs`:
  - On re-add, write the new id's row with `readds + 1`, `stalled = 0` and
    `changed_at = now` before the next check (research R2).
  - Make T024 pass.
- [X] T026 [US3] Write a test that no local file is touched by any action, in
  `putio-sync-daemon/tests/stall_policy.rs`: snapshot a temp download dir (names, sizes,
  mtimes) before and after each action arm (FR-008, SC-006).

**Checkpoint**: every action works headless.

---

## Phase 7: User Story 5 – Quiet logs, events and metrics (P3) PR 2

**Goal**: one stall line and one action line per stall, plus the event and counter.

**Independent test**: freeze a transfer through 10 checks past the threshold and give-up.
The log has exactly one "Transfer stalled" line and one "Stalled transfer given up" line,
one event is sent, and the counter rises by 1.

- [X] T027 [US5] Write a log-capture test in `putio-sync-daemon/tests/stall_policy.rs`,
  using the `tracing` test subscriber already in use in the workspace:
  - Over 10 checks there is exactly one WARN `Transfer stalled` and one WARN `Stalled
    transfer given up`, and the rest are DEBUG.
  - After a restart (a new daemon on the same database), there is no new WARN.
- [X] T028 [US5] Add a CHANGELOG entry for PR 2 under Unreleased in `CHANGELOG.md`:
  - Arr grabs stalled for `give_up_after_days` are handed back to Radarr or Sonarr.
  - The `stalled_action`, `max_readds` and `[arr.categories.*] stalled` settings.
  - The `transfer.given_up` event and the metric.
  - Real-Debrid re-add is experimental.
  - Then run `make ci`, open the PR 2 draft, and run `cargo clean`.

**Checkpoint**: PR 2 complete.

Notes from building PR 2:

- `StalledOwner::owner` is async (it returns a `BoxFuture`), because finding the item
  needs the database.
- The "cancel unsupported" fallback cannot happen: every provider must implement
  `cancel_transfers`, so `Fallback` has no such case.
- The policy step lives in `putio-sync-daemon/src/give_up.rs` and runs through
  `daemon::check_and_give_up`, which the tests call directly. The stale-snapshot case
  is the loop's existing skip: a stale list `continue`s before the step, so there is
  no separate test for it.
- The CLI takes the arr service from the API state and passes it with
  `with_stalled_owner`, so the owner exists wherever the arr service does (a local
  download manager and a database).

---

## Phase 8: User Story 4 – See why, and keep waiting (P2) 🎯 PR 3

**Goal**: Status, Active and Transfers say how long a transfer has been stalled, why, and
what happens next. Keep waiting exempts one transfer, and the Doctor names the planned
action.

**Independent test**: with a stalled transfer, the three pages show the age, reason and
next action. Press Keep waiting, move past give-up, and check that no action runs and the
page says "Keep waiting".

- [ ] T029 [P] [US4] Write the failing API tests:
  - In `putio-sync-api/tests/transfer_actions.rs`: `StallInfo` carries `next_action`,
    `next_action_at`, `keep_waiting`, `readds`, `done` and `fallback` as in
    contracts/interfaces.md, and `next_action` is `null` when the policy is off.
  - `POST /api/putio/transfers/:id/keep-waiting` with `{ "keep_waiting": true }` answers
    200 and persists the flag. It answers 404 when the transfer is not stalled and 400 for
    a bad id. An `rd:` id works.
  - In `putio-sync-api/tests/status_sync.rs`: `GET /api/status` has
    `stalled_transfers { count, past_give_up, items }`, with one item per stalled transfer
    carrying name, age, reason, next action and its time, keep waiting and done, as in
    contracts/interfaces.md.
  - Keep waiting set, then bytes move: the flag stays set (FR-010).
- [ ] T030 [US4] Implement the `StallInfo` fields in
  `putio-sync-api/src/models/transfers.rs`. Compute them with `stall::decide` in
  `putio-sync-api/src/handlers/transfers.rs`. The API state needs the policy (from the
  live config) and the `StalledOwner`, so add `AppState::with_stalled_owner` in
  `putio-sync-api/src/lib.rs` and wire it in `putio-sync-cli/src/commands/daemon.rs`.
- [ ] T031 [US4] Add the keep-waiting route in
  `putio-sync-api/src/routes/putio/transfers.rs`. It calls
  `stall_tracker.set_keep_waiting` and persists through `db.stalls().set_keep_waiting`.
  Add `stalled_transfers` (count, past give-up and the per-transfer `items`) to
  `putio-sync-api/src/routes/system/status.rs`. Make T029 pass.
- [ ] T032 [P] [US4] Add the CLI command `putio-sync transfers keep-waiting <ID> [--off]`
  in `putio-sync-cli/src/commands/transfers.rs`. The CLI talks to the provider directly
  today and cannot see the daemon's in-memory tracker, so:
  - When the daemon's API answers (address and token from the config, as other CLI
    commands that reach the daemon do), call `POST /api/putio/transfers/:id/keep-waiting`.
  - Otherwise write `db.stalls().set_keep_waiting` directly; the daemon reads it at its
    next start. Never write the database while the daemon is running, or its next save
    overwrites the flag.
  - It prints the stall line afterwards and exits 1 with a plain message when the
    transfer is not stalled.
  - `transfers list` shows `stalled 3 d · re-add in 4 d`, taking stall data from the
    daemon's `/api/status` `stalled_transfers.items`, else from `db.stalls().all()`, else no
    marker.
  - Test both paths (a wiremock daemon API, and a temp database with no daemon).
  - Add tests in `putio-sync-cli/tests/cli_ux.rs` and new strings in the CLI i18n catalog
    (`make i18n-cli`).
- [ ] T033 [P] [US4] Update the web UI:
  - In `putio-sync-api/ui/pages/transfers.js` and `putio-sync-api/ui/pages/active.js`,
    extend the stall badge to "Stalled 3 d · availability 0% · will re-add in 4 d", or the
    action done, or "Keep waiting (you chose this)", and add a **Keep waiting** / **Stop
    waiting** button.
  - In `putio-sync-api/ui/pages/status.js`, add a stalled-transfers section from
    `stalled_transfers.items`: one line per transfer with name, age, reason and next
    action and when (or the action taken, "Keep waiting (you chose this)", or "stalled,
    past give-up, waiting for you"), linking to Transfers (FR-012, SC-005).
  - Add new English strings and run `make i18n`. Keep `putio-sync-api/tests/ui_i18n.rs` and
    `ui_js.rs` passing.
- [ ] T034 [P] [US4] Update the Doctor and run log:
  - In `putio-sync-doctor/src/checks/putio.rs`, each stalled transfer's detail adds its
    planned action from `stall::decide`. The check needs the policy and owner in its
    context, the same way `ctx.stalls` arrives.
  - The "Doctor run finished" log line gains `failing = [check ids]` (find the line with
    `grep -rn "Doctor run finished" putio-sync-*/src`).
  - Add tests next to `stalled_transfer_offers_readd` and in
    `putio-sync-doctor/tests/run.rs`.

**Checkpoint**: everything the policy does or plans is visible without reading logs.

---

## Phase 9: User Story 6 – Preview the policy before turning it on (P3) PR 3

**Goal**: Settings shows what unsaved policy settings would do to the transfers stalled
now.

**Independent test**: with two stalled transfers, change the action without saving. The
preview lists each transfer's planned action and time, and nothing is acted on.

- [ ] T035 [P] [US6] Write the failing test in `putio-sync-api/tests/settings.rs`:
  - `POST /api/settings/transfers/stall-preview` with an unsaved policy returns one entry
    per stalled transfer, matching `stall::decide` for that policy.
  - It makes no provider write and no row change.
  - It refuses invalid values with 400.
- [ ] T036 [US6] Implement the preview route in
  `putio-sync-api/src/routes/system/settings.rs`. Add `[transfers]` to the settings API,
  covering the 007 keys and the new ones, if it is not there yet (only
  `finished_retention_hours` is read today). Make T035 pass.
- [ ] T037 [US6] Add a **Transfers** settings card in
  `putio-sync-api/ui/settings/downloads.js`, registered in
  `putio-sync-api/ui/settings/sections.js`:
  - Controls for the stall threshold, give-up days (0 = off), the action, max re-adds and
    the per-arr-category hand-back or notify choice.
  - Next to Re-add, a note that it rarely helps when availability is below 100%.
  - Show which actions each provider supports, from `capabilities` (Real-Debrid marked
    experimental).
  - A live preview list, calling the preview route as the controls change.
  - On save, when more than 3 transfers would be acted on at once, ask first (research R8).
  - Add the strings to i18n and a ? help entry (014).

**Checkpoint**: PR 3 is feature-complete.

---

## Phase 10: Polish (PR 3)

- [ ] T038 [P] Update the user docs:
  - `README.md` (constitution: user-facing changes update the README): the feature line
    that says it "finds stalled transfers" now says it resolves them too (hands arr grabs
    back, or re-adds, cancels or notifies).
  - Add a "Stalled transfers" section to `site/book/src/guides/troubleshooting.md`,
    covering what stalls, what each action does, Keep waiting, and the arr hand-back.
  - Mention it in `site/book/src/guides/radarr-sonarr.md`.
- [ ] T039 [P] Update the ROADMAP.md entry for 074 to "(done)" with its spec link, in the
  same style as 073.
- [ ] T040 Add a CHANGELOG entry for PR 3 under Unreleased in `CHANGELOG.md`: what Status,
  Active and Transfers now say, Keep waiting, the Settings Transfers card with its
  preview, and the Doctor wording. Then run `make ci` and open the PR 3 draft.
- [ ] T041 Validate on the NAS by following [quickstart.md](quickstart.md) § "By hand on
  the NAS" with a branch image. This is read-only until the owner chooses an action. Run
  `cargo clean` afterwards.

---

## Dependencies

```text
Phase 1 → Phase 2 → US2 (Phase 3)                 = PR 1
PR 1 → Phase 4 → US1 (5) → US3 (6) → US5 (7)      = PR 2
PR 2 → US4 (8) ─┬→ Polish (10)                    = PR 3
            US6 (9) ┘
```

- US1 needs T014 (`decide`, `StalledOwner`), T017 and T018. US3 also needs T016
  (`readd`).
- US5's tests ride on the action code from US1 and US3.
- US4 and US6 both need `decide` and the persisted flags, but not each other.

## Parallel opportunities

| Phase | Tasks that can run in parallel |
|---|---|
| Phase 2 | T002, while reading for T005 |
| Phase 4 | T011, T013, T015, T017, T018 (different crates) |
| US1 | T019 (arr), alongside T021 (daemon test) |
| US4 | T032 (CLI), T033 (UI), T034 (Doctor), once T030 and T031 land |
| US6 | T035, alongside US4's UI work |
| Polish | T038, T039 |

## Implementation strategy

- **MVP**: PR 1 (US2) and the US1 part of PR 2. The NAS case, a Sonarr grab stuck for
  weeks, is fixed with nothing else turned on.
- **Then**: US3 and US5 finish PR 2.
- **Then**: PR 3 makes it all visible and adjustable.
