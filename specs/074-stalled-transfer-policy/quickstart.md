# Quickstart: validating the stalled-transfer policy (074)

## Automated (local, no Put.io)

The local gate is `make ci`. To run only the crates this feature touches, without a full
workspace build (which can use around 60 GB of disk), run:

```bash
cargo test -p putio-sync-core stall
cargo test -p putio-sync-db transfer_stalls
cargo test -p putio-sync-client readd
cargo test -p putio-sync-arr stalled
cargo test -p putio-sync-daemon stall
cargo test -p putio-sync-api stall
```

The tests should cover these scenarios, each against stand-ins (wiremock for Put.io and
Real-Debrid, and the arr test server):

| Scenario | Expected |
|---|---|
| A frozen transfer passes the threshold, then the give-up time, with `stalled_action = "readd"` | Cancelled and added again once. The new id's row has `readds = 1`. One `transfer.given_up{action=readded}` is sent. |
| The same transfer freezes again | `notify` only (max_readds reached). No second re-add. |
| The transfer has no magnet | Nothing cancelled. `fallback = no_magnet`. A notification is sent. |
| An arr-owned transfer passes give-up | Item `failed` with "stalled … for 7 d", blocklist `pending`, transfer cancelled. |
| The arr category is set to `stalled = "notify"` | Nothing cancelled. The item is unchanged. |
| The daemon restarts mid-stall | `since` is unchanged. No second `transfer.stuck` and no second "Transfer stalled" line. |
| A stale list during an outage | No row changes and no action. |
| Keep waiting is set, then the daemon restarts and passes give-up | No action. The flag is still set. |
| Bytes move after a stall | The row is reset and action is cleared. keep_waiting stays until the transfer finishes or disappears. |
| A network error while an action runs | Nothing recorded, no event. The next fresh check retries. |
| Re-add's add step fails after the cancel | `action = failed:readd`. The error carries the magnet. A notification is sent. |
| Preview with unsaved settings | The list matches `decide()`. Nothing is acted on. |
| Every action | No local file is created, changed or deleted (temp dir snapshot before and after). |

## By hand on the NAS (after merge, on a branch image)

Follow the "testing a branch image" steps in the NAS notes. This is read-only until you
choose to act.

1. Deploy the image. The first start has no stored records, so every clock starts at
   zero: an old stall is found again after `stall_threshold_hours` and acted on only after
   `give_up_after_days`. To see an action sooner, set `give_up_after_days = 1`. Once the
   threshold passes, **Settings › Transfers** previews each stalled transfer's planned
   action.
2. Restart the container. On **Transfers**, the stalled ages should not reset.
3. Leave `stalled_action = "notify"`. Within one check the past-give-up transfers get one
   notification each, and nothing is cancelled.
4. For the Sonarr-owned one (category `tv`, default `hand_back`), check that Sonarr's
   queue shows it failed and blocklisted, and that Sonarr searches again.
5. In `docker logs putio-sync`, the "Stalled transfer given up" line should appear once
   per transfer. In `/metrics`, `putio_sync_transfers_given_up_total` should be counting.
