# 61: Queue commands that say what they did

**Status:** done (PR #208). **Type:** `fix:`. **Branch:** `fix/queue-commands`

## Problem

`putio-sync queue pause|resume|remove|priority <id>` print success for an id that is not in
the queue: the update matches no row and nobody looks. `pause` and `resume` also set the
status of any row they are given, so `queue resume` on a completed row queues a finished
file again and `queue pause` on a completed or failed row hides it as paused. There is no
`queue retry`; the web UI has one.

## Change

- `queue pause <ids>` pauses rows that are pending. A downloading row is refused with a
  pointer to the web UI: the CLI is another process than the daemon and cannot stop the
  download, so the row would say paused while the file kept downloading (review finding).
  One small addition to the queue repository, `pause_pending`; no schema change.
- `queue resume <ids>` puts paused rows back to pending. It no longer changes a failed or
  completed row. **Behaviour change:** `queue resume` on a failed row used to retry it;
  the message now names `queue retry`.
- `queue retry [ids]` (new, asked for by the user): puts failed rows back to pending, in
  their old place; with no ids, every failed row.
- `queue remove <ids>` and `queue priority <id> <n>` refuse an id that is not in the queue.
- Each command does what it can, prints a line for every id it could not act on with the
  reason (not in the queue, or its status), and exits non-zero when any id was refused.
- `queue pause` and `queue resume` with no ids (the Pause local downloads switch) are
  unchanged. No schema or API change; the repository already has the status-checked
  updates the web UI uses.

## Tests

`putio-sync-cli/tests/queue.rs`, against a seeded database next to a temporary config:
an unknown id fails for each command and changes nothing; pause, resume and retry act only
on rows in the right status and say why not; a mix of good and bad ids does the good ones
and still fails; `retry` with no ids retries every failed row; remove and priority work.

## Success criteria

- [x] The new tests failed before the change
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] CLI catalogs regenerated; docs and changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Review

An independent read-only review found no blocking defect and no path to a wrong remote
delete. Handled:

- `queue pause` on a downloading row marked it paused while the daemon kept downloading
  (the old code did the same). It is now refused, with a pointer to the web UI.
- The tests depended on the machine's language; they now run in English with their own
  `HOME`.
- An id named twice was reported twice. The docs now say a running daemon starts a
  resumed or retried file within about 30 seconds (its idle poll).

Left, outside this change: the daemon sets a failed download's row to `failed` whatever
its status, and the doctor's requeue fix sets `pending` unconditionally.

Six of the first seven tests failed on the old code; the two added after the review were
not run against it. A first full test run had 69 failures because the build disk was full
(375 MB free); after clearing the build folder the same code passed with none.
