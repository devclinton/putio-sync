# 64: A download that fails does not undo a pause

**Status:** done (PR #215). **Type:** `fix:`. **Branch:** `fix/failed-download-keeps-pause`

## Problem

When a download fails, the worker sets its queue row to `failed` whatever the row says by
then. A file paused while its download was on its way out with an error ends up `failed`:
the pause is lost, and the automatic retry of transient failures may start it again. The
stop a pause sends only helps when the download is still running when it arrives. The
same happens to a row removed (nothing to update, harmless) or put back to waiting under
the worker. Found by the review of plan 61.

## Change

- New `QueueRepository::fail_claimed`: sets `failed` only where the row is still
  `downloading`, in one statement, and says whether it changed.
- The download manager uses it in both places a claimed file is marked failed (the
  download failed; the provider refused a link). A row someone changed meanwhile is left
  as it is, with a log line.
- A finished download still completes and removes its row whatever the status: the file
  is there. No schema or API change.

## Tests

`putio-sync-download/tests/paused_failure.rs`, with a local server that drops the
connection part way: the row goes to `failed` when nobody touched it, and stays paused,
waiting or removed when that was done while the download was failing.

## Success criteria

- [x] The pause test failed before the change (seen with the first version of the test,
      in `stop_resume.rs`: "failed" where "paused" was expected)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Review

An independent read-only review found no blocking defect, and confirmed that the change
touches nothing on the success path or remote deletion: it can only make a row less
likely to say `failed`. Handled: the test server now holds the connection until the test
has changed the row, so the tests do not depend on timing.

Known and left:

- The guard checks the row's state, not whose claim it is. With two or more workers, a
  row cancelled through the API (set back to waiting without stopping its worker) can be
  claimed by a second worker, and the first worker's failure then marks that live row
  failed. The old code did the same. A real fix needs a claim token on the row, which is
  a schema change.
- A file paused as its download fails still gets its "download failed" event, hook,
  notification and history entry: those record what happened, the row records what the
  person asked for.
- A pause that arrives after a download has finished does not stop the delete from the
  provider that follows a finished download (unchanged).
- The refused-link call site has no test of its own.

Checks: in the full workspace run two tests failed, both doctor checks that compare with
free disk space (`provider_gates`, doctor `run`); the build disk holding their temporary
files was 99% full. Both pass with the temporary files on a disk that has room. The test
file was changed after that run (the timing fix) and rerun three times on its own.
