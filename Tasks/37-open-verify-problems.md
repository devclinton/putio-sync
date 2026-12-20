# 37: Keep Put.io's copy while a verify run's problem with the local file is open

**Status:** done. **Type:** `fix:`. **Branch:** `fix/keep-putio-copy-on-open-verify-problem`

## Goal

Follows plan 33's known limit. A file counts as "known to match Put.io" when its `downloads` row is
completed with `verify` set. A later verify run that finds a problem with that file leaves `verify`
set and adds an open row (`fixed_at IS NULL`) to `verify_problems`. The row is closed only when a
later check passes (`VerifyRepository::mark_fixed`).

A requeue clears the doubt today: plan 33 checks for an unfinished queue row. These problems are
never queued, so they slip through:

- a report-only run's `mismatch` (`putio-sync-download/src/verify.rs:719`)
- a `mismatch` on a file changed here after download (tagger, post-processing), never replaced
- a `mismatch` whose requeue failed
- `missing`, `unreadable` and the other non-mismatch results (`verify.rs:690`)

Two paths then delete Put.io's copy while the local file is missing or differs (principle IV):

1. Removing a finished Radarr/Sonarr item: `ArrRepository::local_vouched` (`putio-sync-db/src/arr.rs:571`)
2. Storage free-up: `DownloadRepository::freeable` (`putio-sync-db/src/downloads.rs:265`), used at
   `putio-sync-storage/src/lib.rs:425`

## Change

One extra condition in both queries: no open `verify_problems` row for the file, whatever its result.
Any open problem means the local copy is in doubt, and keeping Put.io's copy is the safe side. When
a later check passes, the problem closes and the file counts again. No schema change, no new API.

A problem closes only when a later check passes: a verify run that passes the file
(`putio-sync-download/src/verify.rs:686`) or a download that verifies (`manager.rs:2022`). A file
that is fine again but was never rechecked keeps Put.io's copy until the next verify run. That is
the safe side; running a verify run clears it.
Docs: CHANGELOG (Unreleased/Fixed), the plan 33 known limit, and the doc comments of both methods.

## Files touched

- `putio-sync-db/src/downloads.rs`: `freeable` query and unit test
- `putio-sync-db/src/arr.rs`: `local_vouched` query and unit test
- `putio-sync-arr/tests/service.rs`: one removal test
- `CHANGELOG.md`, `Tasks/33-arr-keep-unverified-remote.md`

## Test plan (failing first)

1. db: `freeable` leaves out a verified row with an open `mismatch` problem, and with an open
   `missing` problem; it lists it again after `mark_fixed`. A fixed (closed) problem doesn't count.
2. db: `local_vouched` is false while any file of the item has an open problem; true after `mark_fixed`.
3. arr service: removing a finished item whose verified file has an open report-only mismatch keeps
   Put.io's files (no delete call), with and without `delete_local`.

## Success criteria

- [x] Tests 1 to 3 fail before the fix and pass after it
- [x] Existing `freeable`, `local_vouched` and storage free-up tests still pass
- [x] Build, test, clippy and fmt pass for the workspace, and `make ci` passes
- [x] Independent review of the diff against this plan

Evidence (2026-12-20, rustc 1.96.0): the three new tests failed before the fix (freeable listed
the file, local_vouched was true, /files/delete was called) and pass after it. Build, clippy, fmt,
workspace tests (3423 passed, 0 failed) and `make ci` passed. Review: ready; the note above on how
problems close was added from it. The book page `site/book/src/radarr-and-sonarr.md` was also
updated.
