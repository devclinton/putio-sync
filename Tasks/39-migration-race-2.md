# 39: Close the two migration races left by plan 34

**Status:** proposed. **Type:** `fix:`. **Branch:** `fix/migration-race-2`
**Needs approval:** changes database migration code (`putio-sync-db`).

## Goal

Plan 34 made adding columns safe when two processes open the same old database (a CLI command while
the upgraded daemon starts). Two known limits remain:

1. **Switching to WAL.** Every connection asks for `journal_mode = WAL`. A database still in the
   older rollback-journal mode (from an old version, or copied or restored without its `-wal`) must
   be switched, which needs an exclusive lock, and SQLite does not wait on its busy timeout for it.
   Measured: from a rollback-journal database, 5 of 80 concurrent opens failed with
   "database is locked".
2. **Rebuilding `pipeline_steps`** (`migrate_pipeline_steps_checks`, `putio-sync-db/src/lib.rs:691`)
   checks the schema, then runs a plain `BEGIN`. Two processes can both decide to rebuild; the
   second can fail when it tries to write, or rebuild a table the first already rebuilt. Only
   databases from before 0.2.0 reach it.

## Change

1. In `Database::new`, before the pool opens, switch the file to WAL once on a single connection,
   retrying "database is locked" for up to the busy timeout (10 s). A database already in WAL
   returns at once without a lock.
2. `migrate_pipeline_steps_checks`: `BEGIN IMMEDIATE` (as `migrate_id_keys` already does), then read
   the schema again inside the transaction and stop if another process already rebuilt it.

No schema change. Behaviour for a single process is unchanged.

## Files touched

- `putio-sync-db/src/lib.rs`
- `putio-sync-db/tests/migration_race.rs`: two new race tests
- `CHANGELOG.md`, `Tasks/34-migration-race.md` (known limits)

## Test plan (failing first)

1. 40 rounds: create a database, switch it to rollback-journal mode, open it twice at once. Both
   opens succeed and the file ends in WAL mode. Fails today (about 5 of 80 opens).
2. 20 rounds: a database with the pre-0.2.0 `pipeline_steps` table and a few rows, opened twice at
   once. Both succeed, the table allows `translate`, and the rows are kept once.

## Success criteria

- [ ] Tests 1 and 2 fail before the fix (or test 2 shows the double rebuild) and pass 10 runs in a row after it
- [ ] Existing migration tests pass
- [ ] Build, test, clippy and fmt pass for the workspace, and `make ci` passes
- [ ] Independent review of the diff against this plan
