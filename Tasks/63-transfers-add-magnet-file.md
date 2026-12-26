# 63: `transfers add` takes .magnet files, as the docs say

**Status:** done (PR #213). **Type:** `fix:`. **Branch:** `fix/transfers-add-magnet-file`

## Problem

`site/book/src/file-formats.md` and `commands.md` say `putio-sync transfers add
movie.magnet` adds the magnet link in the file, and that `transfers add --watch <folder>`
handles "torrents and magnet files". Neither is true for the one-shot command: a `.magnet`
source is refused ("is not a .torrent file" since plan 62, "Invalid source" before), and
the one-shot watch lists `.torrent` files only. The daemon's watcher does read `.magnet`
files.

## Change

The code is made to match the docs, since the watcher already works that way:

- A `.magnet` source is a text file holding one magnet link. Its text is trimmed and must
  start with `magnet:`, as in the watcher. It is read when the sources are checked, so a
  file with no link in it is refused before anything is sent.
- `transfers add --watch <folder>` without `--daemon` adds the folder's `.magnet` files
  too, and matches both extensions in any case, in name order.
- In that scan a `.magnet` file with no link is skipped with a warning, the other files
  are still added, and the run ends with an error (review finding: it would have stopped
  the scan half way, where such files used to be ignored).
- Messages and the `--help` text name `.magnet` files. No change to `--daemon`, to the
  providers, or to any API.

## Tests

- `putio-sync-cli/tests/providers.rs`, against the Real-Debrid mock: a `.magnet` file is
  sent as its link; a one-shot watch of a folder sends its `.magnet` file and ignores
  other files.
- `putio-sync-cli/tests/transfers_add.rs`, without a sign-in: a missing `.magnet` file is
  not found, one without a link is refused after a good source, a good one in upper case
  passes the check.

## Success criteria

- [x] The new tests failed before the change (the end-to-end add did; the others were
      written with the fix)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] CLI catalogs regenerated; changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Review

An independent read-only review found two things to fix, both handled:

- The `--help` change had gone to the hidden, deprecated `create` command. The real
  `transfers add` now names `.magnet` files for its sources and for `--watch`.
- A `.magnet` file with no link stopped the one-shot folder scan half way. It is now
  skipped with a warning, and the run ends with an error.

Left as they are, the same as the daemon's watcher: a `.magnet` file with several lines is
sent whole, a file needs only `magnet:` where a link on the command line needs `magnet:?`,
and a file with a byte-order mark is refused. The one-shot scan still records nothing, so
running it again adds every file again (as it always has for `.torrent` files).

Checks: the full workspace run was on the commit before the review edits, and its only
failure was the CLI string-catalog check, tripped by those edits being made while it ran.
The edits touch the CLI crate only; its lint and tests were rerun on the final code in
both builds.
