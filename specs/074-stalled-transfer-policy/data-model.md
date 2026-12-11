# Data model: Stalled-transfer policy (074)

## Table `transfer_stalls` (putio-sync-db, new)

One row per transfer the tracker is watching for progress, kept across restarts.

| Column | Type | Notes |
|---|---|---|
| `transfer_id` | INT PRIMARY KEY NOT NULL | `RemoteId` as stored elsewhere since 069: a Put.io number as an integer, `rd:…` as text (the 069 convention; not `INTEGER PRIMARY KEY`, which takes only numbers) |
| `hash` | TEXT NULL | btih from the magnet, lower case; carries the re-add count to a new id |
| `downloaded` | INTEGER NOT NULL | bytes at `changed_at` |
| `changed_at` | INTEGER NOT NULL | unix seconds the bytes last moved; the stall's start |
| `stalled` | INTEGER NOT NULL DEFAULT 0 | 1 once past the 007 threshold |
| `reason` | TEXT NULL | `availability:NN`, `no_peers`, `no_progress` |
| `readds` | INTEGER NOT NULL DEFAULT 0 | re-adds already done for this torrent |
| `keep_waiting` | INTEGER NOT NULL DEFAULT 0 | user exemption (FR-010) |
| `action` | TEXT NULL | `arr_failed`, `readded`, `cancelled`, `notified`, or `failed:<kind>` |
| `acted_at` | INTEGER NULL | when `action` ran |

Created with `CREATE TABLE IF NOT EXISTS` in `schema.rs` and added to `migrate()`, as in
`provider_torrents` (071). There's no data migration, because every existing install
starts empty.

**Lifecycle**

```text
(not tracked) --DOWNLOADING seen--> tracking (stalled=0)
tracking --bytes unchanged ≥ threshold--> stalled (stalled=1, reason)
stalled --bytes move--> tracking (stalled=0, reason/action/acted_at cleared; keep_waiting kept)
stalled --decide()=Act, action succeeds or is refused--> acted (action, acted_at)
stalled --decide()=Act, network error--> unchanged (retried at the next check with a fresh list)
acted(readded) --new transfer id--> new row: readds+1, stalled=0, changed_at=now
any --finished / not on a fresh list / cancelled--> row deleted
```

`keep_waiting` ends only when the row is deleted (the transfer finished or disappeared),
as FR-010 says; bytes moving does not end it.

`failed:<kind>` is stored only for a definite refusal (for example the add was refused after
the cancel). A network or timeout error stores nothing, so the next check retries
(spec edge case "provider unreachable").

Rows are written only on change: when a row is new, when it becomes stalled, when the
stall clears, when an action runs, or when keep_waiting is set. The once-a-minute observe
causes no writes while nothing changes. `downloaded` and `changed_at` are written only when
the bytes move.

## Core types (putio-sync-core/src/stall.rs)

- `StallPolicy { give_up_after: Option<Duration>, action: StalledAction, max_readds: u32 }`
  - Built from `TransfersConfig`. A `give_up_after_days` of 0 means `None`, which turns the
    policy off.
- `StalledAction` = `Notify | Readd | Cancel` (non-arr transfers)
- `ArrStalled` = `HandBack | Notify` (per arr category)
- `Owner { category: String }`
  - Returned by `StalledOwner::owner`. `None` means the transfer isn't an arr item's.
- `Action` = `HandBackToArr | Readd | Cancel | Notify`
  - The action actually planned, after the owner and capabilities are known.
- `Decision` = `NotStalled | Exempt | Wait { action, at } | Act(action) | Done { action, at }`
- `decide(record, &policy, owner, arr_stalled, caps, now) -> Decision`
  - A pure function used by the daemon and by the Settings preview.
  - The give-up time counts from `changed_at` (when bytes last moved), not from when the
    stall threshold was crossed: stalled 3 d with a 7-day give-up acts in 4 d.
  - It falls back to `Notify` when `caps` lacks `Readd` (for Re-add) or cancel, and when
    `readds >= max_readds`.

`StallTracker` gains:

- `restore(Vec<StallRow>)`: seeds the records at start.
- `drain_changes() -> Vec<StallChange>`: the rows to write after each `observe`.
- `set_keep_waiting(id, bool)` and `record_action(id, action, at)`.
- `stall` verdicts gain the fields the API needs: `readds`, `keep_waiting` and `action`.

## Provider (putio-sync-client)

- `Feature::Readd`, added to `Feature::ALL` and `Capabilities`.
  - Put.io: yes. Real-Debrid: yes. The test stand-in: configurable.
- `Provider::readd(id) -> ClientResult<Readded { old_id, transfer }>`
  - The default answers `NotAvailable`.

## Config (putio-sync-core/src/config.rs)

| Key | Type | Default | Validation |
|---|---|---|---|
| `transfers.give_up_after_days` | u32 | 7 | 0 (off) or 1–365 |
| `transfers.stalled_action` | `notify`/`readd`/`cancel` | `notify` | enum |
| `transfers.max_readds` | u32 | 1 | 0–5 |
| `arr.categories.<name>.stalled` | `hand_back`/`notify` | `hand_back` | enum |

## Event (putio-sync-core/src/events.rs)

`transfer.given_up` → `Payload::TransferGivenUp(TransferGivenUp)`, with these fields:

- `transfer_id`
- `provider`
- `name`
- `reason`
- `stalled_since`
- `stalled_for_secs`
- `action`: `arr_failed | readded | cancelled | notified`
- `new_transfer_id` (on readd)
- `arr_category` (on arr_failed)
- `error` (when the action failed part-way)

## Metric (putio-sync-telemetry)

`putio_sync_transfers_given_up_total{action}` is a counter. `action` takes one of
`arr_failed`, `readded`, `cancelled`, `notified` and `failed`, so the label set is bounded.
