# 33: Keep Put.io's copy when Radarr/Sonarr removes an item that was never compared

**Status:** proposed. **Type:** `fix:` (data loss). **Branch:** `fix/arr-keep-unverified-remote`

## Goal

When Radarr or Sonarr removes a finished item, delete its files from Put.io only if every local
copy is known to be Put.io's file.

Today `ArrService::remove` (`putio-sync-arr/src/service.rs:2025`) deletes them whenever the item is
`Done`. `Done` comes from `ArrRepository::local_progress` (`putio-sync-db/src/arr.rs:542`), which
accepts any `completed` download row. That includes rows for a same-size file that was already on
disk and never compared (`verify IS NULL`). Such a file may be a different one, so the Put.io copy
may be the only good copy.

PR #149 fixed the same mistake in storage free-up with `DownloadRepository::freeable()`. The arr
path was missed. It breaks Constitution IV and spec 011 FR-017 ("only when the local copy is
complete").

**Reproduced** on `15af1982`: with a row that `freeable()` excludes, `remove` sent
`POST /files/delete` both with and without `delete_local`.

## Design

- Add `ArrRepository::local_vouched(hash) -> DbResult<bool>`: true when the item has files and each
  has a `completed` row with `verify IS NOT NULL` (the `freeable()` rule).
- In `remove`, for a `Done` item, delete from Put.io only when `local_vouched` is true. If it is
  false or the query fails, keep the files and log why, with hash, name and file id.
- `Done` itself is unchanged, so imports are not delayed.
- Removing an unfinished item with "delete data" still deletes from Put.io: nothing claims a good
  local copy exists, and the operator asked for it.
- `flag_fake` is unchanged (documented deviation, operator request).

**Behavior change to approve:** with "delete data", an unverified item's files now stay on Put.io
(spec 011 FR-016 and SC-004 expect no copy left). Local files are still deleted as asked.

**Added in review:** `local_vouched` is also false while any of the item's files has an unfinished
queue row. A verify run that finds a bad copy queues it again but leaves its download row marked
verified, and `remove` would have deleted the good copy on Put.io and cancelled the new download.
Storage free-up already leaves queued files alone.

**Known limit, not fixed here:** a report-only verify run records a mismatch without queuing
anything. Neither this path nor storage free-up looks at open mismatches. Fixed by plan 37,
which also keeps Put.io's copy for any other open verify problem.

## Files touched

- `putio-sync-db/src/arr.rs`: the query and its unit tests
- `putio-sync-arr/src/service.rs`: the check in `remove`
- `putio-sync-arr/tests/service.rs`: new tests. `remove_finished_item_with_data` inserts a row with
  no `verify`, so it must call `set_verified` to represent a real download.
- `specs/011-arr-download-client/spec.md`: FR-017 and SC-004 wording
- `CHANGELOG.md`: a line under Unreleased, Fixed

No schema change and no new dependency. `local_vouched` is a new public method between workspace
crates; the HTTP API is unchanged.

## Test plan (write first, see them fail)

1. `Done` + never compared, `delete_local = false`: no Put.io delete; item no longer tracked.
2. `Done` + never compared, `delete_local = true`: no Put.io delete; local output deleted.
3. Two files, one verified and one not: no Put.io delete.
4. `Done` + verified: Put.io files deleted (existing test, with `set_verified`).
5. Unfinished + `delete_local = true`: Put.io files deleted, as now.
6. `local_vouched`: false for no files, a missing row, a failed row and `verify IS NULL`; true for
   `crc32`, `size` and `none`.

## Success criteria

- [x] Tests 1 to 3 fail before the fix and pass after it
- [x] Tests 4 to 6 pass
- [x] The kept files are logged with a reason
- [x] Build, test, clippy and fmt pass for the workspace, and `make ci` passes
- [x] Independent review of the diff against this plan

Evidence (2026-12-17, rustc 1.96.0): build, clippy and fmt passed; `make ci` passed. Workspace tests: 3417 passed, 1 failed (`putio-sync-precheck` `a_server_that_does_not_answer_times_out`, a wall-clock limit this branch doesn't touch; it passed when run alone).

## Risks

Open PR #147 also edits `putio-sync-arr/src/service.rs`, so expect a small merge conflict there.
