# 45: A config file that does not load is reported, not replaced by defaults

**Status:** done (#185). **Type:** `fix:`. **Branch:** `fix/cli-broken-config`

## Problem

`queue` (all subcommands), `history`, `stat` and `transfers` turned any failure to load
the config file into the default config (`commands/mod.rs:config_and_path`, and a private
`load_config` in `queue.rs`, `history.rs` and `stat.rs`). With a typo in the file, `queue list`
and `history` opened a database in the default place and reported an empty queue or no
history; `transfers` and `add` failed later with a missing sign-in. Nothing named the file.
`status` and `health` already tell a missing file from a broken one.

## Change

- One helper, `commands::config_or_default(path)`: no file gives the default config (not set
  up yet), a file that cannot be read or parsed is an error naming it. The five call paths
  use it.
- Behaviour change, intended: these commands now stop with that error instead of running on
  defaults. `Config::load` fails only on reading, TOML parsing and path expansion; it does no
  other validation, so a config that loads today still loads.
- The parse error text is the existing summary that quotes no file content (no secrets).
- No public API change, no schema change, no new dependency.

## Review

Nothing blocking. Applied: a config link that points nowhere, or a path that cannot be
looked at, is an error too, not "no file". Found and left for separate changes, because they
are not the same fallback: `login` replaces a config that does not load with defaults at
debug level and may then overwrite it (sign-in flow, needs the owner's go-ahead);
`--config` with a broken file in `main.rs` warns and runs on defaults; `Config::load` prints
its failure a second time (plan 46).

## Files touched

- `putio-sync-cli/src/commands/{mod,queue,history,stat}.rs`
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

Unit tests, in each of the four files: a file that does not parse is an error naming it
(failing before the fix); no file gives the defaults; in `mod.rs`, a valid file is read.

## Success criteria

- [x] The four broken-file tests fail before the fix and pass after
- [x] `cargo fmt --check`, strict clippy (full and lite) and the CLI tests pass
- [x] Independent review, findings handled
- [x] PR CI green
