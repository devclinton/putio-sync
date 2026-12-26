# 71: a finished download settles only the row it claimed

**Status:** done (PR #229). **Type:** `fix:`. **Branch:** `fix/complete-under-claim`

## Problem

A download that finished marked its queue row `completed` and then removed it by file
id alone. When the row had changed hands while the download was finishing (cancelled
and queued again by a sync, or put back to waiting and claimed by another worker), the
old download took the new row out of the queue. Plan 69 gave failures a claim check;
completions had none. Plan 70 made this reachable from the Queue page: a cancel after
the last byte lets the download finish with its row already gone.

## Change

- `QueueRepository::complete_claimed(file_id, claim)` deletes the row only if it still
  carries the claim token the worker was given. Status does not matter: a pause or a
  queue stop that came as the download finished removes nothing the user needs, since
  the file is there.
- `run_claimed` uses it instead of `update_status(Completed)` plus `remove`. The
  momentary `completed` status was never seen: the row was removed right after.
- No schema change, no API change, no new dependency.

## Tests

- `putio-sync-download/tests/claimed_completion.rs` (a server that holds the download
  open until the row is changed): a row queued again after a cancel stays `pending`; a
  row claimed again stays `downloading`; a plain finish and a pause as it finishes still
  take the row out.
- `putio-sync-db/tests/queue_claim_token.rs`: the same rules at the repository.

## Success criteria

- [x] The two hand-over tests failed before the change (the new row was removed)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Review

An independent read-only review found no blocking defect: `run_claimed` only ever gets a
row from the claim, which always carries a non-zero token, and nothing read the momentary
`completed` status. Two trade-offs, kept:

- Paths that put a row back to waiting without claiming it (`unclaim_files`, retry,
  `add_redownload`) keep the old token, so the finished download still takes that row
  out. Right for the queue stop: the file is there. Clearing the token there would leave
  a waiting row for a file already on disk.
- A row claimed again by another worker while the first download finished is now left
  to that worker, which downloads again: with delete after download on, it finds the file
  gone on the provider and drops the row; otherwise the existing-file rule decides (by
  default a same-size file with a matching checksum is kept).

## Known and left

- The finished download still deletes the provider's copy when delete after download is
  on, even when its row changed hands: the file is complete and verified on disk, so the
  new row's download finds it there.

Checks: format, build, three lint runs and the lite CLI tests pass; workspace tests
3,893 passed, 0 failed.
