# 70: cancelling a download stops it

**Status:** done (PR #227). **Type:** `fix:`. **Branch:** `fix/cancel-stops-download`

Public API behaviour change approved by the user: "Stop, delete, remove".

## Problem

Three contracts for `DELETE /local/downloads/{id}` disagreed. The web UI's **Stop and
remove** promises "the partial file is deleted and the file leaves the queue"; the API
docs said the file "will not be retried until manually resumed"; the code set the row to
`pending` and never stopped the running download, so it went on, and the file was
claimed and downloaded again. The Radarr/Sonarr service calls the same cancel before it
removes a row, so a removed item kept downloading.

## Change

- `DownloadManager::cancel_download` removes the queue row first (no worker can claim it
  again), then cancels the running download's stop signal, if it is running. The cancel
  is a flag on that download's own `StopSignal`, so it ends with that download and can
  never reach a later download of the same file.
- A download stopped by a cancel deletes its own partial file, so nothing deletes a file
  that is still being written, and nothing is recorded as stopped with bytes on disk.
  When the download was continuing a shorter file found at the real name, that file is
  not deleted: it is put back at its name.
- The check between claiming a row and registering its stop signal (it caught a pause)
  also gives up on a row that was removed or claimed again (plan 69's token).
- API docs and the API reference table updated. No schema change, no new dependency.

## Tests

- `putio-sync-download/tests/stop_resume.rs`: a running download is stopped within 5 s,
  its partial is gone, no file is written, the row is gone, nothing is completed or
  failed, and nothing more is asked for; a waiting file is simply removed; a download
  continuing a file found at the real name puts that file back, nothing deleted.
- `putio-sync-api/tests/queue_actions.rs`: the route takes the row out of the queue (it
  asserted the old "back to pending").

## Success criteria

- [x] Both download tests failed before the change (the download ran on; the row stayed)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog and docs updated
- [x] Independent review, findings handled
- [x] PR CI green

## Review

An independent read-only review found no way for a cancel to cause a remote delete or a
"completed" record. Handled: a cancel during a download that continued a file found at
the real name would have deleted that file (now put back); a cancel mark kept in a set
could outlive its download in a narrow window and delete the partial of a later pause
of the same file (now a flag on the download's own stop signal).

## Known and left

- A download cancelled after its last byte (while it is being checked or moved into
  place) is not stopped; it completes as before, with its row already gone, and with
  delete after download on, the provider's copy is deleted as after any finished
  download.
- When the row was added again after a cancel, the finished first download's
  "completed" and remove steps act on the new row (no claim check there, unlike
  failures).
- A partial left by an earlier stop (a paused file) is not deleted when the waiting file
  is cancelled: its path depends on the layout and is only known to a running download.

Checks on the final code: format, build, three lint runs and the lite CLI tests pass;
workspace tests 3,886 passed, 0 failed. The put-back test was seen failing with the
put-back disabled.
