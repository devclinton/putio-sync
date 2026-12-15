# Contracts: Stalled-transfer policy (074)

## HTTP API

### `StallInfo` (in transfer and active-item responses): new fields

```json
"stall": {
  "since": "2026-12-03T10:00:00Z",          // existing
  "seconds": 259200,                         // existing
  "reason": "availability 0%",               // existing
  "next_action": "readd" | "cancel" | "hand_back" | "notify" | null,
  "next_action_at": "2026-12-10T10:00:00Z" | null,   // null when due now, exempt or done
  "keep_waiting": false,
  "readds": 0,
  "done": { "action": "readded" | "cancelled" | "arr_failed" | "notified",
            "at": "2026-12-10T10:00:05Z", "error": null } | null,
  "fallback": "no_magnet" | "provider_cannot" | "max_readds" | null
}
```

Existing fields don't change. `next_action` is `null` when the policy is off.

### `GET /api/status`: new field

```json
"stalled_transfers": {
  "count": 2,
  "past_give_up": 1,
  "items": [{ "transfer_id": "109630166", "name": "…", "provider": "putio",
              "stalled_for_secs": 1123200, "reason": "availability 0%",
              "next_action": "hand_back", "next_action_at": null,
              "keep_waiting": false, "done": null }]
}
```

`items` lists every stalled transfer, so Status alone says how long each has been stalled
and what happens next (FR-012, SC-005).

### `POST /api/putio/transfers/:id/keep-waiting`

Body `{ "keep_waiting": true | false }`. Returns `200` with the transfer and its
`stall` object. Errors:

- `404`: the transfer is not stalled.
- `400`: the id is invalid.

It works for any provider's id. Sign-in is the same as for the other transfer writes.

### `POST /api/settings/transfers/stall-preview`

The body is the unsaved policy:

```json
{ "give_up_after_days": 1, "stalled_action": "cancel", "max_readds": 1,
  "arr_categories": { "tv": "notify" } }
```

It returns `200` with one entry per stalled transfer:

```json
[{ "transfer_id": "109630166", "name": "…", "provider": "putio",
   "stalled_for_secs": 1123200, "reason": "availability 0%",
   "owner": { "arr_category": "tv" } | null,
   "action": "notify", "at": "2026-12-10T10:00:00Z" | null, "fallback": null }]
```

It reads only and acts on nothing. Its answer is the output of the same `decide` function
the daemon runs.

## Configuration (TOML)

```toml
[transfers]
stall_threshold_hours = 6        # existing (007)
stall_check_interval_secs = 600  # existing (007)
give_up_after_days = 7           # new: 0 turns the policy off (detection only)
stalled_action = "notify"        # new: notify | readd | cancel, for transfers no arr owns
max_readds = 1                   # new: 0–5

[arr.categories.tv]
stalled = "hand_back"            # new: hand_back (default) | notify
```

All of these apply without a restart, and all are documented in `config.example.toml` and
the generated config reference (065).

## Event: `transfer.given_up` (EVENTS.md)

```json
{
  "type": "transfer.given_up",
  "data": {
    "transfer_id": "109630166",
    "provider": "putio",
    "name": "…",
    "reason": "availability 0%",
    "stalled_since": "2026-11-27T08:00:00Z",
    "stalled_for_secs": 604800,
    "action": "arr_failed" | "readded" | "cancelled" | "notified",
    "new_transfer_id": "109700001" | null,
    "arr_category": "tv" | null,
    "error": null | "cancelled, could not add again: …"
  }
}
```

When an action fails part-way (a definite refusal, such as the add refused after the
cancel), `action` is the action that was attempted and `error` says what went wrong; the
metric counts it under `failed`. A network error sends no event, and the next check
retries.

It is sent once per action, to hooks, plugins and notifications. The notification text
uses the existing message map (`putio-sync-notify/src/message.rs`).

## Metrics

| Name | Type | Labels |
|---|---|---|
| `putio_sync_transfers_stalled` | gauge | none (existing) |
| `putio_sync_transfers_given_up_total` | counter | `action` = `arr_failed`, `readded`, `cancelled`, `notified`, `failed` |

## CLI

```text
putio-sync transfers keep-waiting <ID> [--off]
```

- It prints the transfer's stall line afterwards.
- It exits 1 with a plain message when the transfer is not stalled.
- When the daemon is running, it goes through `POST /api/putio/transfers/:id/keep-waiting`
  so the daemon's in-memory tracker sees the change. A direct database write would be
  overwritten by the daemon's next save. When no daemon answers, it writes
  `transfer_stalls.keep_waiting` directly, and the daemon reads it at its next start.

```text
putio-sync transfers list
```

- It gains a stalled marker with the planned action, for example
  `stalled 3 d · re-add in 4 d`. The stall data comes from the daemon's `/api/status`
  `stalled_transfers.items` when it is running, otherwise from `transfer_stalls`. With
  neither, the list shows no marker, as today.

## Log lines

| Level | Message | Fields |
|---|---|---|
| WARN | `Transfer stalled` (existing, once per stall) | transfer_id, name, reason, stalled_for_secs |
| WARN | `Stalled transfer given up` (new) | transfer_id, provider, name, reason, stalled_for_secs, action, new_transfer_id?, arr_category? |
| WARN | `Stalled transfer: action failed` (new) | the same, plus error |

The existing "Doctor run finished" line gains `failing = [check ids]`.

## Trait seam (internal, crate boundary)

`putio_sync_core::stall::StalledOwner`, implemented by `putio_sync_arr::ArrService` and
wired into the daemon by `putio-sync-cli/src/commands/daemon.rs`:

```text
owner(&RemoteId) -> Option<Owner { category }>
give_up(&RemoteId, message: &str) -> BoxFuture<Result<(), String>>
```
