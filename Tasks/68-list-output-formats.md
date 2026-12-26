# 68: queue and transfers lists refuse an unknown output format

**Status:** done (PR #222). **Type:** `fix:`. **Branch:** `fix/list-output-formats`

Left over from plan 65.

## Problem

`queue list`, `queue stats` and `transfers list` took any `--output` value and printed
the table for one they do not have (`xml`, `JSON`, `csv`), exiting 0. A script that
asked for JSON gets a table and no error.

## Change

The argument parser allows `table` and `json` only for those three, as plan 65 did for
`history` and `stat`. The refusal comes before the config, the database or the provider
is touched. `files list` already refuses an unknown format itself and is left as it is.

## Tests

`an_output_format_a_list_command_does_not_have_is_refused` in
`putio-sync-cli/tests/cli_ux.rs`.

## Success criteria

- [x] The test failed before the change (exit 0 where 2 was expected)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Review

An independent read-only review found nothing blocking: exactly the three commands were
changed, none of them ever handled another format, and nothing in the repo passes one.
Handled: the test is pinned to English. Note: `-o JSON` (upper case) is now refused; it
printed the table before.
