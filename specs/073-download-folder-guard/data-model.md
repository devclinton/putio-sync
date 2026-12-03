# Data model: Download folder guard (073)

No database tables change. The guard's state lives in memory, next to the 064 gates.

## FolderReason (closed set)

| Value | Meaning | Fix shown |
|-------|---------|-----------|
| `missing` | The folder does not exist, or is not a folder | Mount the share or check the container's volume for this path |
| `marker` | It exists, but `.putio-sync-folder` is not in it (marker rule on) | If this is the right folder, **Use this folder** / `putio-sync folder confirm`. If not, mount the share |
| `unwritable` | The write test failed | Check permissions, or whether the disk is mounted read-only |
| `timeout` | The probe did not answer within 3 s | The share is not responding; check the NAS or network |

It is used as a metrics label, an event field, a waiting-reason field and an API field.
The values never change once released.

## Hold (extended)

`gates::Hold` gains `Folder { reason: FolderReason }`. Priority: `Folder` > `Window` >
`Space`. The path is not in `Hold` (it is `Rules.dir`), so `Hold` stays `Copy`.

## gates::Rules (extended)

| Field | From config | Default |
|-------|-------------|---------|
| `require_marker: bool` | `download.require_folder_marker` | `true` |

`dir` already exists. Hot reload through `set_rules`. A change to `dir` or `require_marker`
starts a new probe at once.

## FolderState (in Gates)

| Field | Type | Notes |
|-------|------|-------|
| `reason` | `Option<FolderReason>` | `None` = available, or not yet probed |
| `since` | `Option<DateTime<Utc>>` | When the current hold began |
| `probed` | `bool` | A probe has answered since start |

The write test's last pass (reused for 60 s, R3) and the one-probe-at-a-time flag (R2)
live in the probe task (`folder_guard::FolderGuard`), not in `Gates`.

Transitions (each emits one event, one log line, and sets the gauge):

```text
available --probe fails(reason)--> held(reason, since=now)      emit DownloadFolderUnavailable
held(r1)  --probe fails(r2≠r1)--> held(r2, since unchanged)     log only, gauge moves
held      --probe ok-----------> available                      emit DownloadFolderBack(held_secs)
```

At start nothing is held, so the limiter's cached answer does not delay every start by a
second. Instead the queue waits for the first probe before its first claim
(`FolderGuard::ensure_probed` in `process_queue`): a queue never claims before the first
probe.

## Marker file

- Path: `<download folder>/.putio-sync-folder`
- Content: plain UTF-8 text, about 3 lines: what it is, that putio-sync only downloads when
  it is present, and not to delete it. No secrets, ids or timestamps, so it is safe in
  backups and shares.
- Only its presence as a regular file is checked. The content is never parsed.

## Config

```toml
[download]
target_directory = "/downloads"
# Only download when the folder holds .putio-sync-folder (073). Off: only "exists and
# writable" is checked.
require_folder_marker = true
```
