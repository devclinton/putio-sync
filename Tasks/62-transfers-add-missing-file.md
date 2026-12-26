# 62: `transfers add` says a missing .torrent file is missing

**Status:** done (PR #211). **Type:** `fix:`. **Branch:** `fix/transfers-add-missing-file`

## Problem

`putio-sync transfers add typo.torrent` answers "Invalid source: 'typo.torrent'. Must be a
magnet link (magnet:?...) or .torrent file", which reads as if the name were wrong when the
file is simply not there. A source is only taken for a .torrent file when it exists, so the
"File not found" message in the code is never reached. Sources are also checked one at a
time while sending, after signing in: a typo in the last source fails after the earlier
ones were added.

## Change

- Every source is checked before the config is read or anything is sent.
- Each kind of bad source has its own message: a `.torrent` path that does not exist is
  "File not found", a folder points to `--watch`, an existing file of another kind "is not
  a .torrent file", anything else keeps the old "Invalid source" message.
- A `.torrent` extension is accepted in any case for a source named on the command line.
- No change to `--watch`, to what is sent, or to any API.

## Tests

`putio-sync-cli/tests/transfers_add.rs`, run without a sign-in so nothing can be sent: the
four messages, a bad source after a good one fails on the bad source, and good sources get
past the check.

## Success criteria

- [x] The new tests failed before the change (three of four; the fourth passes either way)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Review

An independent read-only review found no blocking or should-fix defect: nothing the old
code accepted is refused, the `--watch` path is still guarded by its own listing, and the
tests cannot send anything (no token). Handled: a redundant second check of each file
source is gone, and the folder hint quotes the path. Left as a finding of its own: the
docs (`file-formats.md`, `commands.md`) say `transfers add movie.magnet` works, and it
never has.

The full checks ran on the commit before these two small edits; the CLI lint and the
CLI tests were rerun after them.
