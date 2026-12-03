# Quickstart: validating the download folder guard (073)

## Automated

```bash
cargo test -p putio-sync-download --test folder_guard
cargo test -p putio-sync-download gates
cargo test -p putio-sync-core path_utils::create_below
cargo test -p putio-sync-doctor download_dir
cargo test -p putio-sync-api --test status
make ci
```

The `folder_guard` integration test, which uses mockito and no network, must show:

| Scenario | Expect |
|----------|--------|
| Folder missing, delete after download on | 0 download requests, 0 `POST /files/delete`, folder not created (SC-001) |
| Folder exists, no marker, no earlier downloads | Same as above, reason `marker` |
| Folder exists, no marker, an earlier recorded download present | Marker written at start; file downloads |
| Marker rule off | Downloads without marker |
| Folder appears mid-test | Queued file downloads within 5 s, no restart (SC-002) |
| Folder removed during a download | Row retried later, no delete (FR-006) |
| Deferred delete while held | `delete_remote` deletes nothing; rows kept |
| Storage free-up with folder missing | Nothing deleted (R5) |

## By hand (macOS or Linux)

1. Run `putio-sync daemon` with `download.target_directory` set to a folder that does not
   exist. Status shows the held headline, Queue shows `folder_hold`, Doctor shows a
   Problem, and no folder appears.
2. `mkdir` the folder. Status now says the marker is missing.
3. Press **Use this folder**. The hold ends at once and queued files download.
4. Delete `.putio-sync-folder`. The hold returns within about 1 s, and one
   `download_folder_unavailable` event is sent (check with a test hook).

## On the NAS (before the PR)

1. Build the branch image and run it as described in the NAS memory, with rollback ready.
2. With the current share mounted, upgrade. There is no hold, and the marker is written by
   adoption (R6). Check the log line.
3. Stop the container, point `/downloads` at an empty host folder, start it, queue one small
   file with delete after download on. It holds, nothing is written, and the Put.io file
   stays.
4. Put the real mount back. It resumes without a restart.
