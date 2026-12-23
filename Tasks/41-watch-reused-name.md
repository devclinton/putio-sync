# 41: A watch file that reuses an uploaded file's name is uploaded

**Status:** done (#180). **Type:** `fix:`. **Branch:** `fix/watch-reused-name`

## Problem

`TorrentWatchCore::process_torrent_file` (`putio-sync-file-manager/src/watcher.rs`) keeps a set
of processed paths in memory. After an upload the path stays in the set, even once the file is
deleted or archived. A different file that later arrives under the same name (Sonarr, a script,
the user) passes the unchanged-signature check and the database checksum check as new, then
hits the path-only fallback and is returned as `AlreadyUploaded`. `scan_directories` then runs
the post-upload action on it: with `delete_after_upload` or an archive folder the new file is
removed without ever being sent to Put.io. Without an action it is skipped until a restart.

The same happens after a restart through the database branch, which also adds the path to the
set when the checksum is known.

## Change

- The core remembers, per processed path, the content checksum the file had when it was
  marked (`processed_content`, private). All four places that mark a path record it.
- The path-only fallback treats the path as processed only when the content is the same. With
  a different checksum the path is dropped from the set and the file is handled as new. With
  no remembered checksum, or an unreadable file, it behaves as before.
- No public API change (`processed_files()` and `with_processed_files` keep their types), no
  schema change, no new dependency.

## Files touched

- `putio-sync-file-manager/src/watcher.rs`
- `putio-sync-file-manager/tests/watch_reused_name.rs` (new)
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

`tests/watch_reused_name.rs`, against a mock Put.io:

- a new file with a deleted file's name is uploaded;
- a new file with an archived file's name is uploaded;
- a kept file whose content is replaced is uploaded;
- after a restart, a new file with a cleaned-up file's name is uploaded;
- without a database, a new file with a deleted file's name is uploaded;
- guards: the same content under the same name is uploaded once, with and without a database.

## Success criteria

- [x] The five "is uploaded" tests fail before the fix (0 uploads) and pass after it; the two
  guards pass both before and after.
- [x] `cargo test -p putio-sync-file-manager --all-features`: all pass (51 tests in 8 files).
- [x] `cargo fmt --check` and `cargo clippy -p putio-sync-file-manager --all-targets
  --all-features -- -D warnings`: pass.
- [x] PR CI green (the workspace gate).
- [x] Independent review: nothing blocking. Applied: the checksum is taken before the upload
  (a file overwritten while the upload runs is seen as new on the next scan), `forget` drops
  the remembered checksum, and a reused name clears the path's size-and-time shortcut.

## Not covered

- A real `.torrent` file (the tests use magnets; the checksum path differs only in how the
  content is hashed).
- Left for a separate change: the `known_unchanged` shortcut matches on size and modified
  time alone. A different file with exactly the same size and timestamp (coarse timestamps on
  FAT or some SMB shares, `cp -p`) is still taken for the recorded one.
