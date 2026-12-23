# 46: Reading the config file prints nothing

**Status:** done (#186). **Type:** `fix:`. **Branch:** `fix/config-load-noise`

## Problem

`Config::load` (`putio-sync-core/src/config.rs`) printed eight progress lines to stderr on
every successful load ("Config::load - checking path", "TOML parsing successful", ...), and a
"Config file does not exist" line when there was none. Most commands load the config, some
twice: one `queue list` printed 16 lines. `--quiet` did not silence them.

## Change

- `Config::load` prints nothing when the file loads or is absent. The returned error still
  says a file was not found.
- The three failure lines (cannot read, cannot parse, cannot expand paths) stay: `login` and
  `--config` go on with defaults after such an error, and the line is the only thing the
  user sees. Callers that return the error print it a second time; that is unchanged.
- No public API change, no schema change, no new dependency.

Found, not changed here: at the default log level the CLI's INFO log lines go to stdout, in
front of the JSON of `queue list -o json`, so the output does not parse without `--quiet`.

## Review

Nothing blocking. One point checked and not needed: with `--config` naming a missing file
the removed line was not the only hint, because `main.rs` prints its own warning. Nothing in
scripts, docs, the Dockerfile or tests depended on the removed lines; hot reload does not
use `Config::load`.

## Files touched

- `putio-sync-core/src/config.rs`
- `putio-sync-cli/tests/cli_ux.rs`
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

In `tests/cli_ux.rs`, running the real binary: a command that reads a valid config prints
nothing on stderr (failing before: 16 lines); a config that does not parse is still
reported. The absent-file line has no test: with `--config` naming a missing file `main.rs`
prints its own warning, and the default path cannot be pointed at a temp folder.

## Success criteria

- [x] The stderr test fails before the fix
- [x] It passes after; `cargo fmt --check`, strict clippy and the core and CLI tests pass
- [x] Independent review, findings handled
- [x] PR CI green
