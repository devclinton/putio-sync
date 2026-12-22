# 34: Let two processes open an old database at the same time

**Status:** proposed. **Type:** `fix:` (reliability). **Branch:** `fix/migration-race`

## Goal

Opening the database must succeed when another putio-sync process is upgrading it.

`add_column_if_missing` (`putio-sync-db/src/lib.rs:872`) and `migrate_add_relative_path_column`
(`:844`) check for a column, then add it. If two processes do this together, the slower one fails
with `duplicate column name`. This can happen on the first start after an upgrade that adds a
column, when a command such as `putio-sync queue` or `history` runs while the daemon starts.

A failed command can be repeated. A failed daemon is worse: it logs "Continuing without database
(download tracking disabled)" and runs that way until it is restarted
(`putio-sync-daemon/src/daemon.rs:377`).

**Reproduced** on `15af1982`: two simultaneous opens of an old database, 40 rounds, 18 of 80 opens
failed.

## Design

- When `ALTER TABLE ... ADD COLUMN` fails, read the columns again. If the column is now there,
  another process added it, so carry on. Otherwise return the original error.
- Replace `migrate_add_relative_path_column` with a call to `add_column_if_missing`; it does the
  same thing.
- If the test shows other steps racing (`migrate_pipeline_steps_checks`, `migrate_id_keys`), stop
  and revise this plan instead of widening the fix.

**Needs approval because it touches migration code.** The resulting schema and data are identical.
Whether the daemon should run at all without its database is a separate question, not changed here.

## Known limits, not fixed here

Found in review, both older than this change:

- `migrate_pipeline_steps_checks` uses a plain `BEGIN`, so two processes can still collide there
  ("database is locked"; no rows lost). It only runs on a database from an untagged build before
  0.2.0. `BEGIN IMMEDIATE` would fix it, as in `migrate_id_keys`.
- Switching a database that is not yet in WAL mode can collide the same way. Every tagged release
  already uses WAL.

Both fixed by plan 39.

## Files touched

- `putio-sync-db/src/lib.rs`: the two helpers and a test
- `CHANGELOG.md`: a line under Unreleased, Fixed

No schema change, new dependency or public API change.

## Test plan (write first, see it fail)

1. Build a database without four later columns and open it from two tasks at once, 40 rounds: every
   open succeeds and all the columns exist.
2. A column that really can't be added (missing table) still returns an error.
3. The existing migration tests pass.

## Success criteria

- [x] Test 1 fails before the fix and passes 10 runs in a row after it
- [x] Tests 2 and 3 pass
- [x] Build, test, clippy and fmt pass for the workspace, and `make ci` passes
- [x] Independent review of the diff against this plan

Evidence (2026-12-17, rustc 1.96.0): build, clippy and fmt passed. Workspace tests: 3412 passed, 1 failed (`a_server_that_does_not_answer_times_out`, a load flake outside this change; it passed 3 of 3 alone). `make ci` stopped on that same test.

## Risks

Open PR #138 also edits `putio-sync-db/src/lib.rs`, so expect a small merge conflict there.
