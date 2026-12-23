# 47: `files delete --before` leaves out files without a readable date

**Status:** in review. **Type:** `fix:`. **Branch:** `fix/delete-before-undated`

## Problem

`files delete --before DATE` (and the top-level `delete`) filters in `filter_files`
(`putio-sync-cli/src/commands/delete.rs`). A file was dropped from the delete list only when
its creation date parsed and was not older. A file with no creation date, or one that did not
parse, stayed in the list: `--all --before 2026-01` would delete files nobody knows to be
older. A date shorter than 10 bytes, or with a multibyte character at the cut, panicked.

## Change

- With `--before`, a file is kept in the delete list only when its creation date is readable
  and older. Any other file is left out, with a warning naming it. No panic.
- Without `--before` nothing changes.
- Behaviour change, intended and in the safe direction: fewer files can be deleted. A
  provider that reports no creation dates deletes nothing under `--before`.
- No public API change, no schema change, no new dependency.

## Files touched

- `putio-sync-cli/src/commands/delete.rs`
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

Unit tests of `filter_files`: with a date filter, a file with no date, an unparseable date, a
short date, a multibyte date and an empty date is left out while a dated older file stays
(failing before the fix: the undated file stayed in the list); without a date filter an
undated file stays.

## Success criteria

- [x] The undated-file test fails before the fix
- [ ] It passes after; `cargo fmt --check`, strict clippy (full and lite) and the CLI tests pass
- [ ] Independent review, findings handled
- [ ] PR CI green
