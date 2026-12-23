# 43: A long file name outside ASCII no longer crashes CLI tables

**Status:** done (#183). **Type:** `fix:`. **Branch:** `fix/cli-long-filename`

## Problem

Four places in the CLI shorten a file name for display by slicing its bytes:
`queue list` (`commands/queue.rs`), `history` (`commands/history.rs`), the `files delete`
preview (`commands/delete.rs`) and the per-file progress bar (`ui/progress.rs`). A name longer
than the column whose cut lands inside a multibyte character (Japanese, accented, emoji)
panics. In `files delete` the panic comes while printing the preview, before the prompt, so
nothing is deleted, but the command cannot be used on such names.

## Change

- The four places use the existing `output::truncate`, which cuts between characters and
  measures terminal columns. The three tables pad the name with `output::pad`, so a wide
  name also keeps its column. ASCII output is unchanged.
- `output::truncate` had no unit tests of its own; five are added.
- No public API change, no schema change, no new dependency.

Left alone on purpose: `files delete --before` slices the first 10 bytes of a file's creation
date (`commands/delete.rs`). A file whose date is missing or unreadable is currently kept in
the delete list; making the slice safe without deciding that question would turn a crash into
a deletion. It needs its own change.

## Review

One blocking finding, fixed: the first version added a second `truncate` next to the one
`output` already had, which would not have compiled. It now uses the existing helper.
Applied as well: padding by columns in the three tables.

## Files touched

- `putio-sync-cli/src/output/mod.rs`
- `putio-sync-cli/src/commands/{queue,history,delete}.rs`, `putio-sync-cli/src/ui/progress.rs`
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

- one test per call site with a long Japanese name (commit 1, failing before the fix);
- unit tests of `truncate`: short, ASCII, wide, accented, width under the ellipsis.

## Success criteria

- [x] The four call-site tests fail before the fix and pass after
- [x] `cargo fmt --check`, strict clippy and the CLI tests pass (full and lite features)
- [x] Independent review, findings handled
- [x] PR CI green
