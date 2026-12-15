# Events

putio-sync puts what happens on one internal event bus. [Event hooks](site/book/src/event-hooks.md)
deliver each event as JSON to a command or a webhook, and later features (Lua plugins,
notifications, media-server refresh) read the same events.

This page is the reference for schema version **1**. The machine-readable form is the JSON
Schema at [`putio-sync-core/src/events/schema.json`](putio-sync-core/src/events/schema.json),
which the API also serves at `GET /events/schema`.

## Envelope

Every event has the same outer fields:

| Field | Type | Notes |
|-------|------|-------|
| `schema_version` | integer | `1` |
| `id` | string | UUID v4, unique per event |
| `type` | string | one of the types below |
| `occurred_at` | string | UTC, RFC 3339 with milliseconds, such as `2026-11-04T09:12:33.120Z` |
| `source` | object | `app` (`"putio-sync"`), `version` (the daemon's version) and `host` (the machine's host name) |
| `data` | object | the fields of that type, below |

## Delivery

**Commands** get the event as one JSON document on stdin. They run as the daemon's user,
with a clean environment: `PATH`, `HOME`, `LANG` and `TZ` from the daemon, the hook's own
`env` entries, and:

| Variable | Value |
|----------|-------|
| `PUTIO_SYNC_EVENT_TYPE` | the event's `type` |
| `PUTIO_SYNC_EVENT_ID` | the event's `id` |
| `PUTIO_SYNC_HOOK_NAME` | the hook's `name` |

No other variable of the daemon's reaches the command, so its Put.io and API tokens do
not. Exit code 0 is a success; any other code, a signal or the timeout is a failure.

**Webhooks** get a `POST` with the event as the body, `Content-Type: application/json`,
`User-Agent: putio-sync/<version>` and the hook's `headers`. A 2xx answer is a success.
A connection error, a timeout, 429 or a 5xx is tried again after 5 s and then 30 s; any
other answer is a failure at once. Redirects are followed only to the same host and port,
at most 3 times.

Events reach each hook in the order they happened, one at a time per hook. A hook that
is slow or down never holds up a sync or another hook; up to 1 000 events wait for it,
and past that the oldest are dropped and counted in
`putio_sync_hook_events_dropped_total`.

## Versioning

- New types and new fields can arrive in any release without a version change. Ignore
  the fields and types you do not know.
- `schema_version` goes up only when a field is removed or renamed, or changes type.

## Event types

### `download.finished`

A file was saved to the download folder. Skipped files (already on disk) send nothing.

| Field | Type | Notes |
|-------|------|-------|
| `file_id` | integer | the Put.io file id |
| `name` | string | the file name as saved |
| `relative_path` | string | the path under the download folder, `/`-separated |
| `local_path` | string | the absolute path on the daemon's disk |
| `size_bytes` | integer | |
| `duration_seconds` | number | how long the download took |
| `average_bytes_per_second` | integer | |
| `resumed` | boolean | `true` when it carried on from a partial file |

```json
{
  "schema_version": 1,
  "id": "5d0b6f1e-6a8e-4c38-9b55-2f9f3e0c1a11",
  "type": "download.finished",
  "occurred_at": "2026-11-04T09:12:33.120Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "file_id": 1234567890,
    "name": "Big.Buck.Bunny.2008.1080p.mkv",
    "relative_path": "Movies/Big Buck Bunny (2008)/Big.Buck.Bunny.2008.1080p.mkv",
    "local_path": "/downloads/Movies/Big Buck Bunny (2008)/Big.Buck.Bunny.2008.1080p.mkv",
    "size_bytes": 2147483648,
    "duration_seconds": 214.6,
    "average_bytes_per_second": 10006912,
    "resumed": false
  }
}
```

### `download.failed`

A download gave up after its retries. A download you stop sends nothing.

| Field | Type | Notes |
|-------|------|-------|
| `file_id` | integer | the Put.io file id |
| `name` | string | the file name |
| `relative_path` | string | where it would have been saved |
| `size_bytes` | integer | |
| `error` | string | what went wrong; URLs in it are shortened, so it holds no token |
| `reason` | string | `network`, `http`, `io`, `integrity` or `other` |
| `attempts` | integer | the most tries the download had (`max_retries` + 1) |

```json
{
  "schema_version": 1,
  "id": "0f6e3b2a-19c4-4f0e-8d0a-6c1b7a9e2d33",
  "type": "download.failed",
  "occurred_at": "2026-11-04T09:20:01.004Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "file_id": 1234567891,
    "name": "episode.mkv",
    "relative_path": "TV/Show/Season 01/episode.mkv",
    "size_bytes": 734003200,
    "error": "HTTP 403 Forbidden from https://s100.put.io/…",
    "reason": "http",
    "attempts": 4
  }
}
```

### `transfer.added`

A transfer appeared on Put.io. The transfers seen when hooks first start are taken as
known, so turning hooks on does not send one event per old transfer. A transfer that is
already finished or failed when it is first seen sends `transfer.added` and then
`transfer.finished` or `transfer.failed`.

| Field | Type | Notes |
|-------|------|-------|
| `transfer_id` | integer | the Put.io transfer id |
| `name` | string | |
| `origin` | string | who added it: `radarr` or `sonarr` (a Radarr or Sonarr category that names the app), `arr` (another Radarr or Sonarr category), `watch`, `manual` or `putio` (outside putio-sync) |
| `status` | string | the Put.io status, such as `IN_QUEUE` or `DOWNLOADING` |
| `size_bytes` | integer or null | |
| `file_id` | integer or null | the Put.io file or folder it made, once known |
| `error` | string or null | |

```json
{
  "schema_version": 1,
  "id": "a3c1f0d2-7b4e-4e8a-9c1d-0e2f3a4b5c66",
  "type": "transfer.added",
  "occurred_at": "2026-11-04T08:00:12.500Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "transfer_id": 98765,
    "name": "Big Buck Bunny (2008)",
    "origin": "radarr",
    "status": "IN_QUEUE",
    "size_bytes": null,
    "file_id": null,
    "error": null
  }
}
```

### `transfer.finished`

Put.io finished a transfer (its files are ready to download).

The fields are those of `transfer.added`.

```json
{
  "schema_version": 1,
  "id": "b4d2e1f3-8c5f-4f9b-8d2e-1f3a4b5c6d77",
  "type": "transfer.finished",
  "occurred_at": "2026-11-04T08:41:57.031Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "transfer_id": 98765,
    "name": "Big Buck Bunny (2008)",
    "origin": "radarr",
    "status": "COMPLETED",
    "size_bytes": 2147483648,
    "file_id": 1234567800,
    "error": null
  }
}
```

### `transfer.failed`

Put.io gave up on a transfer. A failed transfer that later finishes sends
`transfer.finished` too.

The fields are those of `transfer.added`; `error` holds Put.io's message.

```json
{
  "schema_version": 1,
  "id": "c5e3f2a4-9d6a-4a0c-9e3f-2a4b5c6d7e88",
  "type": "transfer.failed",
  "occurred_at": "2026-11-04T10:02:11.870Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "transfer_id": 98766,
    "name": "some.torrent",
    "origin": "watch",
    "status": "ERROR",
    "size_bytes": null,
    "file_id": null,
    "error": "No seeders"
  }
}
```

### `transfer.stuck`

A Put.io transfer has been downloading without new bytes for the stall threshold (feature 030,
using feature 007's stall check, 6 hours by default). It is sent once per stall: a transfer
that moves again and then stalls again sends it again. Stall state is kept across restarts, so
a restart neither resets the clock nor sends it again.

| Field | Type | Notes |
|-------|------|-------|
| `transfer_id` | integer | Put.io transfer id |
| `name` | string | transfer name |
| `reason` | string | `availability N%`, `no peers` or `no progress` |
| `stalled_since` | string | when it last made progress (RFC 3339) |
| `size_bytes` | integer or null | size, when Put.io knows it |
| `percent_done` | integer | Put.io's percent done |

```json
{
  "schema_version": 1,
  "id": "0f6b1c2d-3e4f-4a5b-8c6d-7e8f9a0b1c2d",
  "type": "transfer.stuck",
  "occurred_at": "2026-11-11T16:00:03.118Z",
  "source": { "app": "putio-sync", "version": "0.2.2", "host": "nas01" },
  "data": {
    "transfer_id": 98767,
    "name": "Some.Show.S01E02.1080p",
    "reason": "availability 92%",
    "stalled_since": "2026-11-11T10:00:01.000Z",
    "size_bytes": 1400000000,
    "percent_done": 37
  }
}
```

### `transfer.given_up`

The stalled-transfer policy acted on a transfer that went `[transfers] give_up_after_days`
without new bytes (feature 074). It is sent once per action. A Radarr or Sonarr item is failed
and its release blocklisted (`arr_failed`); any other transfer is added again, cancelled or
only reported, as `stalled_action` says. When the action fails part-way, `action` is the one
attempted and `error` says what went wrong. A network error sends nothing; the next check
tries again.

| Field | Type | Notes |
|-------|------|-------|
| `transfer_id` | integer or string | provider transfer id (`rd:…` for Real-Debrid) |
| `provider` | string | `putio`, `realdebrid`, ... |
| `name` | string | transfer name |
| `reason` | string | `availability N%`, `no peers` or `no progress` |
| `stalled_since` | string | when it last made progress (RFC 3339) |
| `stalled_for_secs` | integer | seconds since then |
| `action` | string | `arr_failed`, `readded`, `cancelled` or `notified` |
| `new_transfer_id` | integer, string or null | the new transfer, after a re-add |
| `arr_category` | string or null | the category whose item was failed |
| `error` | string or null | what went wrong, when the action failed part-way |

```json
{
  "schema_version": 1,
  "id": "4a1e2b3c-5d6f-4a7b-9c8d-0e1f2a3b4c5d",
  "type": "transfer.given_up",
  "occurred_at": "2026-11-18T10:00:05.000Z",
  "source": { "app": "putio-sync", "version": "0.7.0", "host": "nas01" },
  "data": {
    "transfer_id": 98767,
    "provider": "putio",
    "name": "Some.Show.S01E02.1080p",
    "reason": "availability 92%",
    "stalled_since": "2026-11-11T10:00:01.000Z",
    "stalled_for_secs": 604804,
    "action": "arr_failed",
    "new_transfer_id": null,
    "arr_category": "tv",
    "error": null
  }
}
```

### `sync.completed`

A sync run (a pass over Put.io for new files to download) ended, on the schedule or
because you asked for one.

| Field | Type | Notes |
|-------|------|-------|
| `trigger` | string | `schedule` or `manual` |
| `result` | string | `success` or `failure` |
| `error` | string or null | set when `result` is `failure` |
| `started_at` | string | RFC 3339 |
| `duration_seconds` | number | |
| `files_found` | integer | files the run looked at |
| `files_queued` | integer | files it queued for download |
| `files_skipped` | integer | files already downloaded or excluded |
| `files_blocked` | integer | files held back by a rule |
| `files_failed` | integer | files it could not queue |

```json
{
  "schema_version": 1,
  "id": "d6f4a3b5-0e7b-4b1d-8f4a-3b5c6d7e8f99",
  "type": "sync.completed",
  "occurred_at": "2026-11-04T09:00:04.210Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "trigger": "schedule",
    "result": "success",
    "error": null,
    "started_at": "2026-11-04T09:00:00.000Z",
    "duration_seconds": 4.21,
    "files_found": 120,
    "files_queued": 3,
    "files_skipped": 117,
    "files_blocked": 0,
    "files_failed": 0
  }
}
```

### `storage.low`

Free space on Put.io fell below `[storage] warn_free_percent`. It is sent once when the
space drops below the line, and again only after it has gone back above it.

| Field | Type | Notes |
|-------|------|-------|
| `total_bytes` | integer | |
| `used_bytes` | integer | |
| `free_bytes` | integer | |
| `free_percent` | number | |
| `warn_free_percent` | integer | the configured line |

```json
{
  "schema_version": 1,
  "id": "e7a5b4c6-1f8c-4c2e-9a5b-4c6d7e8f9aa0",
  "type": "storage.low",
  "occurred_at": "2026-11-04T09:15:00.000Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "total_bytes": 107374182400,
    "used_bytes": 102005473280,
    "free_bytes": 5368709120,
    "free_percent": 5.0,
    "warn_free_percent": 10
  }
}
```

### `verify.passed`

A new download matched Put.io's CRC32 (or its size, where Put.io has no CRC32). It is sent
just before `download.finished`, after the file got its real name. A "verify everything"
run does not send it (feature 034).

| Field | Type | Notes |
|-------|------|-------|
| `file_id` | integer | the Put.io file id |
| `name` | string | the file name as saved |
| `relative_path` | string | the path under the download folder, `/`-separated |
| `local_path` | string | the absolute path on the daemon's disk |
| `size_bytes` | integer | |
| `method` | string | `crc32` or `size` |
| `crc32` | string or null | Put.io's CRC32 in lower case; `null` when the check was by size |
| `redownloads` | integer | how many times it was downloaded again before it matched |
| `trigger` | string | always `download` |

```json
{
  "schema_version": 1,
  "id": "7c1f0e2a-3b4d-4e5f-8a9b-0c1d2e3f4a5b",
  "type": "verify.passed",
  "occurred_at": "2026-11-04T09:12:33.100Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "file_id": 1234567890,
    "name": "Big.Buck.Bunny.2008.1080p.mkv",
    "relative_path": "Movies/Big Buck Bunny (2008)/Big.Buck.Bunny.2008.1080p.mkv",
    "local_path": "/downloads/Movies/Big Buck Bunny (2008)/Big.Buck.Bunny.2008.1080p.mkv",
    "size_bytes": 2147483648,
    "method": "crc32",
    "crc32": "8f2c1a07",
    "redownloads": 0,
    "trigger": "download"
  }
}
```

### `verify.failed`

A file did not match Put.io. For a new download (`trigger` `download`) the bad copy never
gets its real name; it is downloaded again while `will_redownload` is `true`, and when the
limit is spent `download.failed` follows with reason `integrity`. For a "verify everything"
run (`trigger` `run`) the file on disk is left as it is and queued to be downloaded over,
unless the run was "report only".

| Field | Type | Notes |
|-------|------|-------|
| `file_id` | integer | the Put.io file id |
| `name` | string | the file name |
| `relative_path` | string | the path under the download folder, `/`-separated |
| `local_path` | string | the absolute path on the daemon's disk |
| `size_bytes` | integer | the size Put.io gives |
| `expected_crc32` | string or null | Put.io's CRC32; `null` for a size mismatch |
| `actual_crc32` | string or null | what the file hashed to; `null` for a size mismatch |
| `attempt` | integer | which download this was, `1` for the first; `1` for a run |
| `will_redownload` | boolean | whether it is being downloaded again |
| `trigger` | string | `download` or `run` |

```json
{
  "schema_version": 1,
  "id": "a3d9c2b1-5e6f-4a7b-8c9d-0e1f2a3b4c5d",
  "type": "verify.failed",
  "occurred_at": "2026-11-04T09:12:33.090Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "file_id": 1234567890,
    "name": "Big.Buck.Bunny.2008.1080p.mkv",
    "relative_path": "Movies/Big Buck Bunny (2008)/Big.Buck.Bunny.2008.1080p.mkv",
    "local_path": "/downloads/Movies/Big Buck Bunny (2008)/Big.Buck.Bunny.2008.1080p.mkv",
    "size_bytes": 2147483648,
    "expected_crc32": "8f2c1a07",
    "actual_crc32": "00a1b2c3",
    "attempt": 1,
    "will_redownload": true,
    "trigger": "download"
  }
}
```

### `verify.redownload`

A file is being downloaded again after a mismatch: a new download starting over, or a
"verify everything" run putting it back on the queue.

| Field | Type | Notes |
|-------|------|-------|
| `file_id` | integer | the Put.io file id |
| `name` | string | the file name |
| `relative_path` | string | the path under the download folder, `/`-separated |
| `size_bytes` | integer | |
| `attempt` | integer | the download about to start (`2` is the first re-download); `1` for a run |
| `max_redownloads` | integer | `[download] verify_max_redownloads` |
| `trigger` | string | `download` or `run` |

```json
{
  "schema_version": 1,
  "id": "b4e0d3c2-6f7a-4b8c-9d0e-1f2a3b4c5d6e",
  "type": "verify.redownload",
  "occurred_at": "2026-11-04T09:12:33.095Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "file_id": 1234567890,
    "name": "Big.Buck.Bunny.2008.1080p.mkv",
    "relative_path": "Movies/Big Buck Bunny (2008)/Big.Buck.Bunny.2008.1080p.mkv",
    "size_bytes": 2147483648,
    "attempt": 2,
    "max_redownloads": 2,
    "trigger": "download"
  }
}
```

### `pipeline.step_failed`

A processing pipeline step failed (feature 038). Sent after every failed attempt of a hook step a Subtitles step (feature 025; its `stage` is `subtitles`, its `step` the video's path, and `required` is always `false`) or a translation step (feature 026; its `stage` is `translating`, its `step` the video's path). A translation whose callback never arrives sends it once, with `error` "no callback within N s".

| Field | Type | Notes |
|-------|------|-------|
| `key` | string | the item key, such as `transfer:123` |
| `name` | string | the item name |
| `stage` | string | `pre_download`, `pre_processing`, `subtitles`, `translating`, `post_processing` or `notifications` |
| `step` | string | the step name (the hook's name, or the video for a Subtitles step) |
| `attempt` | integer | the attempt that failed, from 1 |
| `required` | boolean | `true` when the item now waits for you; `false` when the step is retried or given up |
| `error` | string | what went wrong, with secrets removed |

```json
{
  "schema_version": 1,
  "id": "c5f1e4d3-7a8b-4c9d-8e1f-2a3b4c5d6e7f",
  "type": "pipeline.step_failed",
  "occurred_at": "2026-11-05T09:12:33.095Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "key": "transfer:991",
    "name": "Some.Show.S01E01.1080p",
    "stage": "post_processing",
    "step": "tidy",
    "attempt": 1,
    "required": true,
    "error": "exited with code 3"
  }
}
```

### `pipeline.completed`

An item finished its pipeline and at least one optional step was given up (feature 038). Items that
pass cleanly send no event, so nothing changes for people who set no pipeline steps.

| Field | Type | Notes |
|-------|------|-------|
| `key` | string | the item key |
| `name` | string | the item name |
| `warnings` | array of string | the optional steps that were given up |

```json
{
  "schema_version": 1,
  "id": "d6a2f5e4-8b9c-4dae-9f20-3b4c5d6e7f80",
  "type": "pipeline.completed",
  "occurred_at": "2026-11-05T09:20:01.412Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "key": "transfer:991",
    "name": "Some.Show.S01E01.1080p",
    "warnings": ["tidy"]
  }
}
```

### `doctor.problem`

A doctor check is a problem now and was not in the previous run (feature 030). Scheduled runs and
runs from the Doctor page both count. A check that stays a problem sends nothing more; one that is
fixed and comes back sends it again. Warnings send nothing.

| Field | Type | Notes |
|-------|------|-------|
| `check` | string | the check id, such as `disk_space` |
| `title` | string | the check's title |
| `summary` | string | what it found |
| `area` | string | `Put.io`, `Sync`, `Local` or `Connectivity` |
| `item_count` | integer | items it found; 0 for checks that do not count |

```json
{
  "schema_version": 1,
  "id": "1a2b3c4d-5e6f-4a7b-9c8d-0e1f2a3b4c5d",
  "type": "doctor.problem",
  "occurred_at": "2026-11-11T06:00:12.540Z",
  "source": { "app": "putio-sync", "version": "0.2.2", "host": "nas01" },
  "data": {
    "check": "disk_space",
    "title": "Disk space",
    "summary": "2.1 GB free on /data, below the 5 GB minimum",
    "area": "Local",
    "item_count": 0
  }
}
```

### `pipeline.finished`

An item left the processing pipeline: every step passed, or a `pre_download` step skipped it. Sent once per item, after the last step, so it is the event that says the item's files are ready (downloaded, subtitled, translated). `pipeline.completed` is still sent as well when optional steps were given up. An item that waits for the operator sends nothing until it goes on and finishes.

| Field | Type | Notes |
|-------|------|-------|
| `key` | string | the item key |
| `name` | string | the item name |
| `category` | string or null | the item's category, such as `sonarr`; `null` when it has none |
| `source` | string | where the item came from, as a step hook's `source` |
| `folder` | string | the item's folder on the daemon's disk; empty when nothing was downloaded |
| `files` | array of string | the item's files as paths under `folder`, `/`-separated; empty for `skipped` |
| `result` | string | `success`, `warnings` (optional steps were given up) or `skipped` (a `pre_download` step skipped the item) |
| `warnings` | array of string | the optional steps that were given up; empty unless `result` is `warnings` |
| `duration_seconds` | number | from the item entering the pipeline to this event |

```json
{
  "schema_version": 1,
  "id": "7d3f2ece-d9f1-4849-ac2a-813b270e534c",
  "type": "pipeline.finished",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "key": "transfer:991",
    "name": "Some.Show.S01E01.1080p",
    "category": "sonarr",
    "source": "putio",
    "folder": "/data/Some.Show.S01E01.1080p",
    "files": [
      "episode.mkv",
      "episode.en.srt"
    ],
    "result": "success",
    "warnings": [],
    "duration_seconds": 412.6
  }
}
```

### `putio.unreachable`

The daemon's Put.io calls have all failed for 60 seconds (connection errors, timeouts or 5xx answers). Sent once per outage; `putio.recovered` follows when a call gets an answer again. A refused token is not an outage: see `auth.expired`.

| Field | Type | Notes |
|-------|------|-------|
| `since` | string | when the first failed call of the outage was made |
| `error` | string | what the last failed call ran into: `network_error` or `server_error` |

```json
{
  "schema_version": 1,
  "id": "09ba243b-cb4f-4275-adc3-f8e7e3db9cff",
  "type": "putio.unreachable",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "since": "2026-11-27T19:04:11.250Z",
    "error": "network_error"
  }
}
```

### `putio.recovered`

Put.io answered again after a `putio.unreachable`. Sent once per outage, and only when the unreachable event was sent.

| Field | Type | Notes |
|-------|------|-------|
| `since` | string | when the outage began |
| `outage_seconds` | number | how long the outage lasted |

```json
{
  "schema_version": 1,
  "id": "8a7c7d9a-abaf-42a8-a77f-554da042e4b5",
  "type": "putio.recovered",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "since": "2026-11-27T19:04:11.250Z",
    "outage_seconds": 184.2
  }
}
```

### `auth.expired`

Put.io refused the daemon's token (a 401 or 403 answer to listing files or transfers, or reading the account). Sent once; not again until a call with a working token has succeeded.

| Field | Type | Notes |
|-------|------|-------|
| `message` | string | what to do about it |

```json
{
  "schema_version": 1,
  "id": "5a3f10cb-3871-4de8-a9e8-f171844f2aa1",
  "type": "auth.expired",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "message": "Put.io refused the token; sign in again"
  }
}
```

### `storage.recovered`

Put.io free space is back above `storage.warn_free_percent` after a `storage.low`. Sent once per recovery. The fields are those of `storage.low`.

| Field | Type | Notes |
|-------|------|-------|
| `total_bytes` | integer | account size |
| `used_bytes` | integer |  |
| `free_bytes` | integer |  |
| `free_percent` | number | free space as a percentage of the size, one decimal |
| `warn_free_percent` | integer | the configured `storage.warn_free_percent` |

```json
{
  "schema_version": 1,
  "id": "5ba30239-1aee-40ef-ad4a-2cbe0e3a74af",
  "type": "storage.recovered",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "total_bytes": 1099511627776,
    "used_bytes": 769658139443,
    "free_bytes": 329853488333,
    "free_percent": 30.0,
    "warn_free_percent": 10
  }
}
```

### `local_disk.low`

The disk that holds the download folder went below the doctor's free-space line: its **Disk space** check is a warning or a problem (under 10% free, less room than the queue needs, or under `download.min_free_space_mb`). Checked on each doctor run; sent once per crossing. `storage.low` is about Put.io's storage, not this disk.

| Field | Type | Notes |
|-------|------|-------|
| `path` | string | the download folder |
| `total_bytes` | integer | the disk's size |
| `free_bytes` | integer |  |
| `free_percent` | number | free space as a percentage of the size, one decimal |
| `summary` | string | the doctor check's summary |

```json
{
  "schema_version": 1,
  "id": "1dccb6d6-48cb-4d01-af49-5d6af213a41e",
  "type": "local_disk.low",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "path": "/data",
    "total_bytes": 4000787030016,
    "free_bytes": 215842357248,
    "free_percent": 5.4,
    "summary": "201 GB free of 3.6 TB (5%)."
  }
}
```

### `local_disk.recovered`

The download folder's disk is back above the doctor's free-space line after a `local_disk.low`. Sent once per crossing, with the same fields.

| Field | Type | Notes |
|-------|------|-------|
| `path` | string | the download folder |
| `total_bytes` | integer | the disk's size |
| `free_bytes` | integer |  |
| `free_percent` | number | free space as a percentage of the size, one decimal |
| `summary` | string | the doctor check's summary |

```json
{
  "schema_version": 1,
  "id": "8683fcb2-3808-4fb8-acde-564cb0ffb9ae",
  "type": "local_disk.recovered",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "path": "/data",
    "total_bytes": 4000787030016,
    "free_bytes": 1280251849605,
    "free_percent": 32.0,
    "summary": "1.2 TB free of 3.6 TB (32%)."
  }
}
```

### `download_folder.unavailable`

The download folder is missing, has no `.putio-sync-folder` marker, cannot be written to, or did not answer within 3 seconds (feature 073). Every download is held: nothing is claimed, running downloads wait in place, and nothing is deleted from Put.io. Sent once when the hold begins; a change of reason during the hold sends nothing.

| Field | Type | Notes |
|-------|------|-------|
| `path` | string | the download folder |
| `reason` | string | `missing`, `marker`, `unwritable` or `timeout` |

```json
{
  "schema_version": 1,
  "id": "4f0f5c2e-9d61-4a43-a7a5-0b7f4fd0d8a2",
  "type": "download_folder.unavailable",
  "occurred_at": "2026-12-02T09:14:03.000Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "path": "/downloads",
    "reason": "missing"
  }
}
```

### `download_folder.back`

The download folder is available again after a `download_folder.unavailable`, and downloads go on. Sent once per hold.

| Field | Type | Notes |
|-------|------|-------|
| `path` | string | the download folder |
| `held_secs` | integer | how long downloads were held |

```json
{
  "schema_version": 1,
  "id": "a3d1e0b4-5f7c-4e1a-9a52-1c2b8e7d6f30",
  "type": "download_folder.back",
  "occurred_at": "2026-12-02T09:19:15.000Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "path": "/downloads",
    "held_secs": 312
  }
}
```

### `arr.unreachable`

Calls to a configured Radarr or Sonarr server have all failed for 60 seconds (it could not be reached, or timed out). Sent once per outage and per server. putio-sync checks each server every 15 minutes, so an outage is announced at the second failed check. An answer of any kind, a refused API key included, is not an outage.

| Field | Type | Notes |
|-------|------|-------|
| `kind` | string | `radarr` or `sonarr` |
| `url` | string | the server's address: scheme, host and port only |
| `since` | string | when the first failed call of the outage was made |
| `error` | string | what the last failed call ran into: `unreachable` or `timed_out` |

```json
{
  "schema_version": 1,
  "id": "c893e1ef-5660-4c56-abac-5ce3e0280e73",
  "type": "arr.unreachable",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "kind": "sonarr",
    "url": "http://nas01:8989",
    "since": "2026-11-27T19:04:11.250Z",
    "error": "unreachable"
  }
}
```

### `arr.recovered`

A Radarr or Sonarr server answered again after an `arr.unreachable`. Sent once per outage, and only when the unreachable event was sent.

| Field | Type | Notes |
|-------|------|-------|
| `kind` | string | `radarr` or `sonarr` |
| `url` | string | the server's address: scheme, host and port only |
| `since` | string | when the outage began |
| `outage_seconds` | number | how long the outage lasted |

```json
{
  "schema_version": 1,
  "id": "7c8c5e39-cfd3-4dc2-a1d1-a072989fdf8b",
  "type": "arr.recovered",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "kind": "sonarr",
    "url": "http://nas01:8989",
    "since": "2026-11-27T19:04:11.250Z",
    "outage_seconds": 312.0
  }
}
```

### `sync.started`

A sync run began. Every `sync.started` is followed by one `sync.completed` with the same `trigger` and `started_at`.

| Field | Type | Notes |
|-------|------|-------|
| `trigger` | string | `schedule` or `manual` |
| `started_at` | string | when the run started; the same value as in its `sync.completed` |

```json
{
  "schema_version": 1,
  "id": "f768b24d-494a-48b0-a5d3-8d6bb88ca0fc",
  "type": "sync.started",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "trigger": "schedule",
    "started_at": "2026-11-27T19:04:11.250Z"
  }
}
```

### `download.started`

A download of one file began. Sent once per attempt, before that attempt's `download.finished` or `download.failed`. Files that are skipped (already on disk) send nothing.

| Field | Type | Notes |
|-------|------|-------|
| `file_id` | integer | the Put.io file id |
| `name` | string | the file name |
| `relative_path` | string | the path under the download folder, `/`-separated |
| `size_bytes` | integer |  |
| `resumed` | boolean | `true` when it carries on from a partial file |
| `resumed_from_bytes` | integer | bytes already on disk; 0 for a fresh download |

```json
{
  "schema_version": 1,
  "id": "3027e70d-78be-4ed1-a9ad-f24f34cade74",
  "type": "download.started",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "file_id": 123456789,
    "name": "episode.mkv",
    "relative_path": "Shows/episode.mkv",
    "size_bytes": 1400000000,
    "resumed": true,
    "resumed_from_bytes": 350000000
  }
}
```

### `download.progress`

How far a running download is. Sent at most once per file every 10 seconds while the file downloads, and only when a hook or plugin subscribes to it: **`"*"` does not include it**, a hook or plugin must list `download.progress` by name. A download that ends within 10 seconds sends none.

| Field | Type | Notes |
|-------|------|-------|
| `file_id` | integer | the Put.io file id |
| `name` | string | the file name |
| `relative_path` | string | the path under the download folder, `/`-separated |
| `size_bytes` | integer | the file's full size |
| `downloaded_bytes` | integer | bytes on disk so far |
| `percent` | number | `downloaded_bytes` of `size_bytes`, one decimal |

```json
{
  "schema_version": 1,
  "id": "639af8f1-cef1-470c-ac1f-f5197fd222c2",
  "type": "download.progress",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "file_id": 123456789,
    "name": "episode.mkv",
    "relative_path": "Shows/episode.mkv",
    "size_bytes": 1400000000,
    "downloaded_bytes": 700000000,
    "percent": 50.0
  }
}
```

### `subtitles.found`

The pipeline's subtitles step saved at least one subtitle file for a video. Sent once per video and attempt that saved something.

| Field | Type | Notes |
|-------|------|-------|
| `key` | string | the item key |
| `name` | string | the item name |
| `video` | string | the video, as the step names it (its path under the item's folder) |
| `languages` | array of string | the languages saved |
| `files` | array of string | the subtitle files written, absolute paths |

```json
{
  "schema_version": 1,
  "id": "54b6cdb2-3195-489a-ab06-d6560e088b6c",
  "type": "subtitles.found",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "key": "transfer:991",
    "name": "Some.Show.S01E01.1080p",
    "video": "episode.mkv",
    "languages": [
      "en"
    ],
    "files": [
      "/data/Some.Show.S01E01.1080p/episode.en.srt"
    ]
  }
}
```

### `subtitles.missing`

The pipeline's subtitles step ended for a video with wanted languages that still have no subtitle. A video can send both this and `subtitles.found`, when some languages were found and others were not.

| Field | Type | Notes |
|-------|------|-------|
| `key` | string | the item key |
| `name` | string | the item name |
| `video` | string | the video, as the step names it |
| `languages` | array of string | the wanted languages with no subtitle |

```json
{
  "schema_version": 1,
  "id": "270e8b00-0da8-48b0-a319-579e834bcca4",
  "type": "subtitles.missing",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "key": "transfer:991",
    "name": "Some.Show.S01E01.1080p",
    "video": "episode.mkv",
    "languages": [
      "es"
    ]
  }
}
```

### `translation.finished`

The pipeline translated a subtitle and saved it. A language that already had a subtitle sends nothing.

| Field | Type | Notes |
|-------|------|-------|
| `key` | string | the item key |
| `name` | string | the item name |
| `video` | string | the video, as the step names it |
| `language` | string | the language translated to |
| `detail` | string | the step's result line |

```json
{
  "schema_version": 1,
  "id": "d2a418ff-a9a0-4e76-a981-ca57153b57f1",
  "type": "translation.finished",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "key": "transfer:991",
    "name": "Some.Show.S01E01.1080p",
    "video": "episode.mkv",
    "language": "es",
    "detail": "es: saved episode.es.srt from en (412 cues, 6 chunks, 0 retries, 0 splits)"
  }
}
```

### `translation.failed`

A translation attempt failed or got no answer in time; an optional step that is retried sends one per failed attempt. `pipeline.step_failed` is sent as well, as for any step.

| Field | Type | Notes |
|-------|------|-------|
| `key` | string | the item key |
| `name` | string | the item name |
| `video` | string | the video, as the step names it |
| `language` | string | the language asked for |
| `error` | string | what went wrong, secret-free; cut at 4 096 bytes |

```json
{
  "schema_version": 1,
  "id": "1e1e1e68-f446-406a-a545-53bb92fbefd8",
  "type": "translation.failed",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "key": "transfer:991",
    "name": "Some.Show.S01E01.1080p",
    "video": "episode.mkv",
    "language": "es",
    "error": "the translator answered 503"
  }
}
```

### `cleanup.deleted`

putio-sync deleted files from Put.io: after downloading them (`download.delete_after_download`), or to keep the account under the storage budget (`storage.budget_enabled`). Sent once per delete call that Put.io accepted.

| Field | Type | Notes |
|-------|------|-------|
| `file_ids` | array of integer | the Put.io ids deleted |
| `count` | integer | how many ids |
| `reason` | string | `downloaded`, or `storage_budget` for a budget run |

```json
{
  "schema_version": 1,
  "id": "6e3a4550-f0c0-4250-adf6-8b7e36377a8e",
  "type": "cleanup.deleted",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "file_ids": [
      123456789
    ],
    "count": 1,
    "reason": "downloaded"
  }
}
```

### `daemon.started`

The daemon finished starting: its hooks and plugins are loaded and its loops are about to run. The version is in the envelope's `source`.

| Field | Type | Notes |
|-------|------|-------|
| `pid` | integer | the daemon's process id |

```json
{
  "schema_version": 1,
  "id": "30a7b413-8a54-4498-adc5-0d8042a0e99f",
  "type": "daemon.started",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "pid": 4242
  }
}
```

### `daemon.stopping`

The daemon is stopping (a signal, or a restart into an update). Hooks and plugins get about 2 seconds to handle the events still queued, this one included; plugins then get `on_unload`.

| Field | Type | Notes |
|-------|------|-------|
| `uptime_seconds` | number | how long the daemon ran |

```json
{
  "schema_version": 1,
  "id": "918d819b-f6c9-4e4f-a874-4563865ad477",
  "type": "daemon.stopping",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "uptime_seconds": 86400.5
  }
}
```

### `config.changed`

The daemon applied a changed configuration, from a save in Settings or the API, or an edit of `config.toml`. Only the names of the top-level sections that differ are sent, never a value.

| Field | Type | Notes |
|-------|------|-------|
| `sections` | array of string | the changed top-level sections, sorted |

```json
{
  "schema_version": 1,
  "id": "81fdeb6d-42db-4204-a56c-8f731d4e0a38",
  "type": "config.changed",
  "occurred_at": "2026-11-27T19:04:11.250Z",
  "source": { "app": "putio-sync", "version": "0.4.0", "host": "nas01" },
  "data": {
    "sections": [
      "download",
      "hooks"
    ]
  }
}
```

### `hook.test`

Sent only to one hook, by the **Send test event** button in Settings › Integrations › Event hooks or
`POST /hooks/test`. A hook gets it whatever its `events` say, and `"*"` does not include
it. Nothing else receives it.

| Field | Type | Notes |
|-------|------|-------|
| `hook` | string | the hook's name |
| `message` | string | |

```json
{
  "schema_version": 1,
  "id": "f8b6c5d7-2a9d-4d3f-8b6c-5d7e8f9aabb1",
  "type": "hook.test",
  "occurred_at": "2026-11-04T09:30:00.000Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "hook": "notify",
    "message": "Test event from putio-sync"
  }
}
```

### `plugin.test`

Sent only to one plugin, by the **Send test event** button in Settings › Plugins or
`POST /plugins/test`. A plugin gets it whatever its `events` say, and `"*"` does not
include it. Nothing else receives it, hooks included.

| Field | Type | Notes |
|-------|------|-------|
| `plugin` | string | the plugin's name |
| `message` | string | |

```json
{
  "schema_version": 1,
  "id": "0c3e7a51-6b2f-4f0e-9a1d-2b7c8d9e0f12",
  "type": "plugin.test",
  "occurred_at": "2026-11-04T09:30:00.000Z",
  "source": { "app": "putio-sync", "version": "0.1.1", "host": "nas01" },
  "data": {
    "plugin": "ntfy",
    "message": "Test event from putio-sync"
  }
}
```

## Pipeline step hooks

A hook with a `stage` is not an event hook: it is a step that runs once for an item in
that stage (feature 038). It gets no event; it gets the item.

- **Command.** The environment has `PUTIO_SYNC_ITEM_KEY`, `PUTIO_SYNC_ITEM_NAME`,
  `PUTIO_SYNC_ITEM_CATEGORY`, `PUTIO_SYNC_ITEM_SOURCE` (`arr`, `watch` or `sync`),
  `PUTIO_SYNC_ITEM_DIR` and `PUTIO_SYNC_ITEM_STAGE`, and `PUTIO_SYNC_ITEM_JSON`, the path of a
  temp file with the item as JSON, removed after the run. Standard input is empty.
- **Webhook.** A POST with the same JSON as the body.
- **Plugin** (feature 057). `plugin = "name"` in place of `command` or `url` calls that
  plugin's `on_item(item, stage)` with the item JSON as a table. Nothing, `true` or `"done"`
  is done, `"skip"` is the skip result, and `{ fail = "why" }`, an error, a timeout or a
  memory stop is a failure. It runs on the plugin's own queue with the plugin's limits, not
  `timeout_secs`. A plugin that is missing, off, broken or has no `on_item` fails the step
  with a message that names it, and the doctor says so. See
  [PLUGINS.md](PLUGINS.md#pipeline-steps).
- **The item JSON** has `key`, `name`, `category`, `source`, `dir`, `stage`, `transfer_id`
  and `files`, a list of `{relative_path, size, putio_id}` with the paths relative to `dir`.
- **Result.** Exit 0 or a 2xx answer is done. Anything else is a failure, and a command
  that runs past `timeout_secs` is a timeout. In `pre_download` only, exit 10 or a 2xx
  answer with the body `{"action":"skip"}` skips the item: its queued files are removed.
  Elsewhere that result counts as done.
- **After a failure.** A required step (the default) stops the item and waits for you to
  Retry or Skip it on the Active page. An optional step is retried after each wait in
  `[pipeline] optional_retries`, then given up, and the item finishes with a warning.
  Each failed attempt sends `pipeline.step_failed`; `pipeline.completed` is sent only
  when the item ends with warnings.
- **Idempotent, please.** A step can run again: after a restart that interrupted it, or
  when you press Retry. Write it so that running it twice leaves the same files.
