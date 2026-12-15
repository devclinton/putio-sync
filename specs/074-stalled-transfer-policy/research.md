# Research: Stalled-transfer policy (074)

What already exists on main (v0.6.0), what this feature adds, and the decisions behind
the design. Code references are as of commit e50c247c.

## What 007 and later work already do

| Spec item | State on main | Where |
|---|---|---|
| Detect a stall (threshold, reason) | Done | `putio-sync-core/src/stall.rs` `StallTracker::observe` |
| One `transfer.stuck` event per stall | Done | `stall.rs` `stuck_event`, `core/src/events.rs` |
| Log "Transfer stalled" once per stall | **Done** (debug afterwards) | `daemon.rs` `observe_stalls`, `StallTracker::first_report` |
| Skip a stale list kept during an outage | **Done** | `daemon.rs` `run_stall_loop` (`snapshot.stale` → skip) |
| Doctor lists each stalled transfer with age and reason | **Done** in the check's details; only the hourly log line counts | `putio-sync-doctor/src/checks/putio.rs:108` |
| Stalled-count gauge | Done | `putio-sync-telemetry/src/transfers.rs` |
| Manual re-add (Put.io) | Done | `PutioApiClient::readd_transfer`, `POST /api/putio/transfers/:id/readd` |
| Stall state survives a restart | **Missing**: in memory only | `StallTracker.records` |
| Any automatic action | **Missing** | — |
| Arr hand-back for a stalled grab | **Missing** | — |
| Re-add on Real-Debrid for a running torrent | **Missing**: `retry` refuses non-failed torrents | `client/src/realdebrid.rs:1446` |

The NAS (0.5.0) showed one warning per sweep for some transfers. Main logs once per stall
but forgets on restart, so each restart logs again; persisting the record (below) fixes
that. FR-016 therefore needs only the new action log line.

## R1. Where the stall record lives

- **Decision**: a new SQLite table `transfer_stalls` in `putio-sync-db`, read once by the
  daemon at start to seed the `StallTracker`. After each `observe`, the changes are written
  back: new stalls, cleared stalls and actions.
- **Rationale**: `core` cannot depend on `db` (Principle I, and `db` already depends on
  `client`). The tracker stays a plain in-memory structure with two new methods,
  `restore(records)` and `drain_changes()`, so its unit tests keep running without a
  database. The daemon already holds the database.
- **Alternatives**:
  - A JSON file in the config dir: rejected, because every other piece of state is in
    SQLite and it would need its own atomic write.
  - Storing `changed_at` only and re-deriving the rest: rejected, because the Keep waiting
    flag and the re-add count have to persist too.

## R2. Keying the record across a re-add

- **Decision**: the record is keyed by the transfer id, and it also stores the torrent's
  info hash (taken from the magnet). On a re-add, the daemon writes a fresh record for the
  new transfer id with `readds = old + 1` and the stall cleared, before the next check.
- **Rationale**: a re-added transfer gets a new id on both providers. Without carrying the
  count forward, `max_readds` could never be reached.
- **Alternative**: keying by hash only. Rejected, because two transfers of one hash can
  exist briefly, and a transfer without a magnet has no hash.

## R3. Handing a stalled arr grab back to the arr

- **Decision**: a trait in core, `StalledOwner`, defined in `putio-sync-core/src/stall.rs`.
  `ArrService` implements it, and the CLI's daemon command wires it in. This is the same
  pattern as `ArrService::set_gate(Arc<dyn PipelineGate>)`.
  - `owner(&RemoteId) -> Option<Owner { category }>`: is this transfer an arr item's, and
    which category?
  - `give_up(&RemoteId, message) -> Result<()>`: set the item `failed` with the message,
    blocklist `pending` when the category has a blocklist server, then cancel the transfer.
    This reuses `db.arr().set_state(.., ArrState::Failed, .., blocklist)` and the cancel in
    `ArrService::remove` (`service.rs:2007`).
- **Rationale**: `putio-sync-daemon` does not depend on `putio-sync-arr`, and should not
  (the arr crate depends on download, precheck and so on). The existing blocklist pass
  retries the arr call when the arr is unreachable, which covers that edge case.
- **Alternative**: adding a dependency from daemon on arr. Rejected, because it widens the
  daemon's build graph for one call.

## R4. Re-add as a provider operation

- **Decision**: a new `Provider::readd(id) -> ClientResult<Readded>`. The default answers
  `NotAvailable`, with a new `Feature::Readd` in `Capabilities`.
  - **Put.io** wraps the existing `readd_transfer`, which cancels and adds again from the
    magnet into the same folder.
  - **Real-Debrid** moves the body of `retry` into a shared helper (delete, then add again
    from the hash) without the "only failed" check. `retry` keeps that check and calls the
    helper.
  - **The multi-provider wrapper** routes by owner, as `retry` does.
- **Rationale**: FR-009 needs to know up front what each provider can do, and
  `Capabilities` is how 069/071 already say that.
- **Alternative**: reusing `Provider::retry`. Rejected, because on Put.io it means "retry an
  errored transfer", a different API call that does nothing for a running one.

## R5. Where the decision is made

- **Decision**: the decision is a pure function in core:
  `stall::decide(record, policy, owner, capabilities, now) -> Decision`. It returns `Wait
  { until }`, `Act(Action)`, `Exempt` or `Done`, and it drives both the daemon and the
  Settings preview (FR-014).
- **Rationale**: one function means the preview cannot disagree with what the daemon does.
  It is testable without time or I/O, which keeps the Principle III tests cheap.

## R6. Where the policy runs

- **Decision**: in the existing stall loop (`run_stall_loop`), straight after `observe`,
  on the same fresh list. It handles at most one action per transfer per check, and
  actions run one after another, never in parallel.
- **Rationale**: the loop already skips stale lists (FR-003) and follows
  `stall_check_interval_secs` live. Running actions one at a time keeps a burst of
  give-ups from hammering the provider.

## R7. Configuration shape

- **Decision**:
  ```toml
  [transfers]
  give_up_after_days = 7      # 0 = policy off (detection only)
  stalled_action = "notify"   # notify | readd | cancel  (non-arr transfers)
  max_readds = 1

  [arr.categories.tv]
  stalled = "hand_back"       # hand_back (default) | notify
  ```
- **Rationale**: this extends the existing `TransfersConfig` and `ArrCategory`. A value of
  0 for off avoids a second switch (Principle VII). A category with no table gets
  `hand_back`.
- **Hot reload**: `TransfersConfig` already reaches the daemon live (`daemon.rs:231`). The
  new fields ride along, and `ArrCategory` is read per decision.

## R8. Shortening the give-up time

- **Decision**: no bulk catch-up. Each check acts on every transfer that is due. When a
  saved change would act on more than 3 transfers at once, Settings shows the preview list
  and asks for confirmation. The engine does not throttle.
- **Rationale**: the user sees exactly what will happen, and the engine stays simple.

## R9. Notify-only notification

- **Decision**: Notify-only sends `transfer.given_up` with `action = "notified"`. The
  notify crate maps it to a message, as it does `transfer.stuck`. The record keeps
  `acted_at`, so it is sent once.
- **Rationale**: this reuses the 030 channels and the plugin and hook fan-out with no new
  path.

## R10. Doctor and Status wording

- **Decision**: the Doctor check's details gain the planned action ("will re-add in 4 d",
  "past give-up, waiting for you", "Keep waiting"), and the hourly "Doctor run finished"
  log line names the failing check ids. That covers the NAS finding where 149 of 184 runs
  read "problem" with no reason. Status gains a stalled-transfers line in its headline
  list. Active and Transfers extend the existing badge text.
- The status API adds `next_action` and `next_action_at` to `StallInfo`; the UI formats
  them through i18n keys.
