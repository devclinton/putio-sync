# 65: history and stat: dates, totals and output formats

**Status:** done (PR #217). **Type:** `fix:`. **Branch:** `fix/history-stat-dates`

## Problem

`history` and `stat` had no integration tests. Writing them found:

1. `--until DAY` left the day out. `history` compared with `DAY 00:00:00` and `stat`
   with the bare `DAY`, which sorts before every time on that day. One day
   (`--since D --until D`) showed only an entry made at midnight, or nothing.
2. The footer of `history` ("Showing 1 - 2 of N entries") counted the whole history when
   a date range was given, and offered `--offset` for entries the range does not hold.
3. An `--output` value the command does not have (`xml`, `JSON`, `csv` for `stat`)
   printed the table and exited 0.

## Change

- One `day_bound` helper in `commands/mod.rs` replaces the two copies of the date parser:
  `--since` is the first second of its day, `--until` the last. Days are UTC, as the
  stored timestamps are.
- `HistoryRepository::count_by_date`, sharing its filters with `query_by_date`, for the
  footer. `query_by_date` breaks timestamp ties by id, as `query` does.
- `--output` is checked by the argument parser for both commands.
- Extension totals of equal size are ordered by name, so the order is the same each run.
- No schema or API change.

## Tests

`putio-sync-cli/tests/history_stat.rs` (12 tests) runs the binary against a seeded
database: order, action filter, date ranges in every accepted form, footer totals,
paging, CSV quoting, bad dates, bad formats, totals, by-extension, and an empty database.

## Success criteria

- [x] The tests for the three problems failed before the change (5 of 12 failed: the
      three problems, and the by-extension test on the tie order)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog and docs updated
- [x] Independent review, findings handled
- [x] PR CI green

## Known and left

- Days are UTC, not the machine's time zone.
- `files list` and `queue list` still fall back to the table for an unknown `--output`.
- JSON from `history` carries sizes and speeds as display text, not numbers.
- The delete row seeded by the tests is stamped with the current time; the tests assume
  the clock is past January 2025.
- The two reworded `--until` help lines are untranslated until translations are rerun.

## Review

An independent read-only review found nothing blocking: every writer stores timestamps
as `YYYY-MM-DD HH:MM:SS` in UTC, so comparing text with the day's first and last second
is right; only `stat` and `history` had their `--output` restricted; the other callers
of the range queries are unchanged.
