# 50: Signing in never replaces a config file that does not load

**Status:** done (#190). **Type:** `fix:`. **Branch:** `fix/login-broken-config`

Touches the sign-in command, so it was raised with the owner first; the sign-in itself (the
OAuth exchange, tokens, what is saved for a config that loads) is not changed.

## Problem

`putio-sync login` saves the new sign-in into the config file. `load_or_create_config`
(`putio-sync-cli/src/commands/login.rs`) turned a file that did not load (a TOML typo, an
unreadable file) into the default config, logged only at debug. The save then wrote defaults
plus the token over the file: every other setting in it was lost. The early read at the top
of `execute_login` ignored the failure too, so the browser sign-in ran first.

## Change

- A config file that exists but does not load stops `login` with an error naming it and
  saying why, before a browser opens or a token is asked for. The file is left as it is.
- No file, or an empty one, still starts from the defaults.
- Applies to the Put.io sign-in and to `--provider real-debrid` (both save through the same
  function).
- No change to what is saved, no schema change, no new dependency.

Plan 49 (a broken `--config` file "runs on defaults") needed no change: after #185 every
command loads its own config and stops on a broken one. The startup warning in `main.rs`
only concerns the logging settings, and `status`/`debug` go on by design to show what is
wrong.

## Review

Nothing blocking. Every sign-in path stops before a network call, browser or prompt, and
every save in `login.rs` goes through the function that now refuses. The other config
writers (API settings and providers, the setup wizard, daemon and server start) already
refuse or back up a file that does not load. Left as they are: `--no-save` refuses too (the
file is needed to know the provider); a config link that points nowhere counts as no file.

Follow-up for the owner, not done here because it changes what a sign-in writes: for a
config that loads, `login` rewrites the whole file, which drops comments and unknown keys and
expands `~` paths. `Config::edit_sign_ins` already saves a sign-in without that.

## Files touched

- `putio-sync-cli/src/commands/login.rs`
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

Unit tests in `login.rs`: a file that does not parse is an error naming it and is unchanged
(failing before the fix); `execute_login` with such a file returns the error at once for
both providers and leaves the file alone; no file and an empty file give the defaults.

## Success criteria

- [x] The broken-file test fails before the fix
- [x] It passes after; `cargo fmt --check`, strict clippy (full and lite) and the CLI tests pass
- [x] Independent review, findings handled
- [x] PR CI green
