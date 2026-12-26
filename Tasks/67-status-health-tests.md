# 67: status and health: tests, and health sees a held download folder

**Status:** done (PR #220). **Type:** `fix:`. **Branch:** `test/status-command`

## Problem

`status` and `health` had no integration tests. Writing them found:

1. `health` printed "System is healthy" and exited 0 while the download folder guard
   (feature 073) held every download: a folder with no `.putio-sync-folder` file, which
   is what an unmounted share looks like. `status` showed the held folder; `health`, the
   command a monitor runs, did not look.
2. Both commands wrote and deleted `.putiosync_test` in the download folder and ignored
   the result, even in a folder that is held. The guard's own probe already tests
   writing, and only in a confirmed folder.

## Change

- `health` prints the download folder line `status` prints, and a held folder makes it
  exit 1.
- The unused write test is removed.
- No schema or API change.

## Tests

`putio-sync-cli/tests/status.rs` (10 tests) runs the binary. Put.io is never asked: the
configs have no sign-in or name Real-Debrid, which is a mock server. Covered: no config,
no sign-in, a config that does not load, queue counts from the database, watch folders
missing, a provider that answers, refuses the token or cannot be reached, a missing
download folder, a held one; the token never appears in output; nothing is written
beside the log.

## Success criteria

- [x] The held-folder test failed before the change
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Known and left

- `health` now runs the folder check's write test (one small file made and removed in a
  confirmed folder) each time, as `status` already did. A monitor running `health`
  every 30 seconds does that each time.
- A missing download folder is reported twice by `health` (config check and folder
  line).

- With a Put.io sign-in, `status` asks the real Put.io and the address cannot be pointed
  at a mock from the command line, so that path has no test here.
- The first line of `status` says "Daemon Health - Uptime: 0s": it is this process, not
  the daemon. The health check names are not translated.
- `status --detailed` is only checked to run and to print JSON that parses.

## Review

An independent read-only review found nothing blocking. Handled: the docs' compose
health check comment and the download folder section now say `health` fails on a held
folder; the changelog says which test file is gone and which stays; the tests ignore
proxy settings. `health` blocks at most 3 seconds on a share that hangs.

Checks: the first full run failed the strict lint on one line of the new test file
(fixed); its workspace tests passed (3,865, 0 failed). Format, both strict lint runs and
the CLI crate's tests (249 passed) were rerun on the final code.
