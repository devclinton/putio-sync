# 48: A command's log lines go to stderr, so its output can be piped

**Status:** done (#189). **Type:** `fix:`. **Branch:** `fix/cli-logs-to-stderr`

## Problem

Every command except `doctor`, `setup`, `archive` and `search` wrote its log lines to stdout.
At the default level that is several INFO lines in front of the result, so
`putio-sync queue list -o json | jq` (and `--json`, `--csv` elsewhere) failed unless
`--quiet` was added.

## Change

- `putio_sync_core::logging::console_to_stderr(bool)` chooses where console log lines go;
  `init_logging`'s console layers write through it. The default is stdout, as before.
- `main.rs` sends the log to stderr for every command except `daemon` and `server`, whose
  log on stdout is what a container's log collector reads.
- Visible change: for one-shot commands, log lines move from stdout to stderr. Results
  (tables, JSON, CSV, messages printed by the command) stay on stdout. Log files, levels and
  formats are unchanged.
- No config or schema change, no new dependency.

## Review

Nothing blocking. Every service (Docker, snap, launchd, Windows) runs `daemon`, which keeps
stdout; nothing in tests, scripts or packaging reads log lines from a one-shot command's
stdout. Applied: the test clears `RUST_LOG`, and the changelog says scripts must read stderr
and names `transfers add --watch`. Left: the fallback `logging::init`, used only when the
normal setup fails, still writes to stdout.

## Files touched

- `putio-sync-core/src/logging.rs`, `putio-sync-cli/src/main.rs`
- `putio-sync-cli/tests/cli_ux.rs`
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

`tests/cli_ux.rs`, running the real binary: `queue list -o json` with the default log level
prints only JSON on stdout (failing before: log lines first), and its log lines are on
stderr. This replaces the stderr-is-empty assertion of plan 46, keeping its check that no
config-reading lines appear.

## Success criteria

- [x] The JSON test fails before the fix and passes after
- [x] `cargo fmt --check`, strict clippy and the core and CLI tests pass
- [x] Independent review, findings handled
- [x] PR CI green
