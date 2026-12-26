# 69: a claim token on queue rows

**Status:** done (PR #225). **Type:** `fix:`. **Branch:** `fix/queue-claim-token`

Schema change approved by the user ("Add the claim token"). Left over from plan 64.

## Problem

Plan 64 made a worker mark its file failed only while the row is still `downloading`.
That checks the row's state, not whose claim it is. With two or more workers, cancelling
a running download through the API (`DELETE /local/downloads/:id`, also used by the
Radarr/Sonarr service) puts the row back to `pending` without stopping the worker; a
second worker claims it, so it is `downloading` again; when the first download then
fails, the first worker marks the second worker's live row failed. The same with a row
removed and added again under a running download.

## Change

- New column `download_queue.claim INTEGER NOT NULL DEFAULT 0`, added with
  `add_column_if_missing` (safe to repeat, and when two processes open an old database at
  once). 0 means no claim was made since the column was added.
- `claim_next_pending_fitting` sets a new token on each claim, in the same single
  statement (SQLite `random()`, never 0), and returns it with the row.
- `fail_claimed(file_id, claim)` fails the row only while it is `downloading` under that
  token. The download manager passes the token of the claim it holds at both places a
  claimed file is marked failed.
- `QueueItem.claim` is `#[sqlx(default)]` (a read-only open of an old database has no
  column) and `#[serde(skip)]`: it is never sent out. API responses are built field by
  field and do not include it.
- No new dependency. The success path and remote deletion are unchanged.

## Tests

- `putio-sync-db/tests/queue_claim_token.rs` (5): every claim has a new token; a failure
  settles only its own claim; an old claim does not settle a row removed and added
  again; a paused row is not failed even by its own claim; an old database gets the
  column, also when opened twice at once.
- `a_failure_does_not_settle_a_later_claim_of_the_same_file` in
  `putio-sync-download/tests/paused_failure.rs`, end to end through the download manager.

## Success criteria

- [x] The end-to-end test failed before the change ("failed" where "downloading" was
      expected)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Known and left

- A cancelled download keeps running to its end; the cancel does not stop it. When it
  finishes, it completes the file and removes the row, as before.

## Review

An independent read-only review found one blocking defect, fixed: a doctor test built a
`QueueItem` without the new field and would not compile. Otherwise fine: `random()` is
evaluated afresh for each claim and `RETURNING *` returns it; `download_queue` is not
rebuilt by the id-key migration, so the column cannot be dropped; the claim is the only
path that sets a row downloading for a worker; a read-only open of an old database reads
`claim` as 0; an older binary running against the new column can only leave a failure
unmarked, never mark a wrong row; the end-to-end test is not racy with one worker.

Checks: the doctor fix was made while the full run was still building (before any test
code was compiled), so the run covers it: format, build, three lint runs and the lite
CLI tests pass; workspace tests 3,883 passed, 0 failed.
