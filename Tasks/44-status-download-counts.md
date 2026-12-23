# 44: `status` shows the real download counts

**Status:** done (#184). **Type:** `fix:`. **Branch:** `fix/status-download-counts`

## Problem

`putio-sync status` (plain, `--json`, `--detailed`) and `debug` always reported 0 queued,
0 active, 0 completed and 0 failed. `generate_download_status`
(`putio-sync-cli/src/commands/status.rs`) filled only the configured worker count and the
API check; the count fields of `DownloadStatus` were never written. The output contradicted
`queue stats` and the database.

## Change

- `status` reads the queue counts from the database with `queue().get_stats()`, the query
  `queue stats` uses: queued = pending, active = downloading, plus completed and failed.
- The command is not the daemon, so "workers active" is the number of rows being
  downloaded, capped at the configured workers. The detailed report's `Workers: N/M active`
  line prints that instead of the uncapped download count.
- Without a database the counts stay zero and none is created. A database that cannot be
  read is logged as a warning and the rest of the status still prints.
- The database is opened read-only: `status` never migrates it or waits on the daemon.
- The health check "Downloads queued but no active workers" could never fire while the
  counts were zero. From the database a stopped or paused daemon, download hours and the gap
  between two files look the same, and `health` exits 1 on any warning, so it is now an
  informational line ("Downloads queued, none in progress") and `health` exit codes do not
  change.
- The summary line printed active downloads over active workers; it now prints active
  downloads and the configured workers.
- "Completed" counts rows still in the queue, which are pruned after a few days: recent, not
  a lifetime total.
- JSON field names are unchanged. No schema change, no new dependency.

## Review

Nothing blocking. Applied: read-only open, the summary line, and the health check no longer
a warning. Noted, not changed: `downloading` rows left by a crash show as active until the
daemon next starts.

## Files touched

- `putio-sync-cli/src/commands/status.rs`, `putio-sync-cli/src/diagnostics.rs`
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

Unit tests in `status.rs` against a temp database and a config without sign-in (no API call):

- the counts come from the queue (failing before the fix);
- more downloading rows than workers shows every worker busy (failing before the fix);
- an empty queue gives zeros; without a database the counts are zero and none is created.

## Success criteria

- [x] The two count tests fail before the fix and pass after
- [x] `cargo fmt --check`, strict clippy (full and lite) and the CLI tests pass
- [x] Independent review, findings handled
- [x] PR CI green
