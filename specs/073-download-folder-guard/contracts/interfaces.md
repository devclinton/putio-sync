# Contracts: Download folder guard (073)

## HTTP API

### `GET /api/system/status`: new field

```json
"download_folder": {
  "state": "available" | "held",
  "reason": "missing" | "marker" | "unwritable" | "timeout",   // only when held
  "path": "/downloads",
  "since": "2026-12-02T09:14:03Z"                               // only when held
}
```

Existing fields are unchanged. Clients that ignore unknown fields keep working.

### `POST /api/system/download-folder/check`

Runs the probe at once (FR-007). No body. Answers `200` with the same `download_folder`
object. Needs the same sign-in as other `/api/system` writes.

### `POST /api/system/download-folder/confirm`

Writes the marker into the configured download folder and then probes.
Body: none, or `{ "path": "<new folder>" }` when Settings confirms a folder that is about
to be saved.

| Answer | When |
|--------|------|
| `200` + `download_folder` | Marker written (or already there) |
| `404` `{ "error": "folder_missing" }` | The folder does not exist; nothing is written or created |
| `409` `{ "error": "not_writable" }` | The marker could not be written |
| `400` | `path` is not absolute |

Same sign-in and CSRF rules as other settings writes.

### Queue and Active waiting reason (066), new code

```json
{ "code": "folder_hold", "reason": "marker", "path": "/downloads", "setting": "download.require_folder_marker" }
```

`setting` is present only for `marker`.

## Events (hooks, plugins, notifications)

| Event | Payload |
|-------|---------|
| `download_folder.unavailable` | `{ "path": "...", "reason": "missing" }` |
| `download_folder.back` | `{ "path": "...", "held_secs": 312 }` |

Dot names, like every other event type (`local_disk.low`).

Both are added to `putio-sync-core/src/events/schema.json`. Each is sent once per hold
(FR-009).

## Metrics

`putio_sync_download_folder_held{reason}`: a gauge, 1 for the reason in force and 0 for
the other three. When the folder is available, all four are 0.

## CLI

| Command | Behaviour |
|---------|-----------|
| `putio-sync folder confirm [PATH]` | Writes the marker into `PATH` (default: the configured folder). Exit 1 with a message if the folder is missing or not writable. Never creates the folder. |
| `putio-sync status` | Adds a "Download folder" line: `available`, or `held: <reason>` with the fix. `--json` adds the `download_folder` object. |

## Config

`download.require_folder_marker` (bool, default `true`), hot reloaded. Listed in
`config-reference.md` and checked by `Config::validate` (a bool cannot be invalid, so no
new check).
