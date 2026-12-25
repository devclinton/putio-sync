# 58: A saved color choice for the CLI's log lines

**Status:** in review. **Type:** `feat:`. **Branch:** `feat/cli-saved-color`

## Problem

The only color the CLI prints is in its log lines, and nothing chose it. The log layers
used the library default, which colors every line unless `NO_COLOR` is set: a daemon's log
in a file, a pipe, `docker logs` or journald was full of escape codes, and a person who
wanted color off (or on, in a log viewer that shows it) had to set an environment variable
on every run.

## Change

- `[logging] color`: `auto` (default), `always` or `never`. `auto` colors lines on a
  terminal, unless `NO_COLOR` is set (and not empty) or `TERM` is `dumb`. The terminal is
  the stream the log goes to: stdout for `daemon` and `server`, stderr for other commands.
- `--color auto|always|never`, a global flag, wins for that run.
- The log file is never colored (as before). JSON console output has no color.
- Read at startup, like the other console settings (`restart.rs`).
- **Behaviour change:** with the default, log lines that do not go to a terminal are now
  plain text. `color = "always"` brings the old output back.
- Not in the web UI's settings: it is a console matter. A settings save from the UI keeps
  the value in the file. No new dependency.

## Tests

- `putio-sync-core` `logging::tests`: default and old configs, the three choices against
  terminal, `NO_COLOR` and `TERM`, the run's choice over the config.
- `putio-sync-cli/tests/cli_ux.rs`: a piped run is plain by default, colored when the
  config or the flag asks, and the flag wins; an unknown choice names the valid ones.

## Success criteria

- [x] The new tests failed before the change (they did not compile)
- [x] `cargo fmt --check`, strict clippy (full and lite), core, CLI and API tests pass
- [x] Config reference and CLI catalogs regenerated, their checks pass
- [x] Independent review, findings handled
- [x] PR CI green

## Files touched

`putio-sync-core/src/logging.rs`, `putio-sync-core/src/restart.rs`,
`putio-sync-cli/src/cli.rs`, `src/main.rs`, `src/logging.rs`, `tests/cli_ux.rs`,
`putio-sync-cli/i18n/*.json`, `config.example.toml`, `site/book/src/config-reference.md`,
`site/book/src/configuration.md`, `sync-and-watch.md`, `web-ui.md`, `CHANGELOG.md`.

## Review

Nothing blocking. Handled:

- The fallback logger (used when the config does not load) wrote to stdout while color was
  decided from stderr, and ignored the setting. It now takes the logging config and writes
  to the same stream the choice is made for.
- The docs' lists of restart-only logging settings did not name `color`; added, with a
  Color section in `configuration.md`.
- The example config's wording now says which stream `auto` looks at.
- The CLI catalogs were stale for the new flag's help; regenerated.

Known limits: the new help string is untranslated; the setting is not in the web UI.
