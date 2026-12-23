# 42: The unchanged-file shortcut never hides a different watch file

**Status:** done (#182). **Type:** `fix:`. **Branch:** `fix/watch-unchanged-shortcut`

## Problem

`TorrentWatchCore::process_torrent_file` (`putio-sync-file-manager/src/watcher.rs`) skips the
read and hash of a file the database already knows when its size and modified time match what
was recorded for the path (`known_unchanged`). Two things make that wrong (left open by
plan 41):

- The entry outlives the file. After the watcher deletes or archives an already-uploaded file,
  a different file arriving under the same name with the same size and modified time is
  returned as `AlreadyUploaded` and is deleted or archived without being sent. Magnet links
  often have the same length, and copies that preserve times (`cp -p`, rsync, Explorer, an
  archive extraction) give the same modified time.
- A kept file replaced in place with the same size and modified time is skipped until a
  restart.

## Change

- When the watcher deletes or archives a file, the path's `known_unchanged` entry is dropped,
  so whatever arrives next under that name is read and hashed. This holds on every platform.
- The signature also carries the inode change time on Unix. A write or a replacement moves it
  even when the modified time is set back, and a program cannot set it. A spurious change only
  costs one re-hash, which still ends in `AlreadyUploaded`.
- Elsewhere (Windows) the signature carries the creation time instead, which a new file of
  the same name gets afresh. An entry whose signature no longer matches is dropped.
- `TorrentWatcher::forget` drops the path's entry too, like the other per-path records.
- No public API change, no schema change, no new dependency.

Not covered, Windows only: a kept file overwritten in place with the same size and modified
time keeps its creation time and is skipped until a restart; it is not removed. A file removed
by something other than the watcher and recreated under the same name within about 15 seconds
can inherit the old creation time (file-system tunnelling), and with the same size and
modified time would still be taken for the old one. The Windows code is not compiled or run
locally; only the full CI run covers it.

## Review

No blocking findings. Applied: creation time in the signature off Unix, dropping an entry on a
mismatch, and unit tests that prove the entry is dropped on delete and on archive (the
integration test alone passes on Unix through the change time).

## Files touched

- `putio-sync-file-manager/src/watcher.rs`
- `putio-sync-file-manager/tests/watch_reused_name.rs`
- `CHANGELOG.md` (Unreleased/Fixed)

## Test plan

Added to `tests/watch_reused_name.rs`, against a mock Put.io:

- a new file with a cleaned-up file's name, size and modified time is uploaded;
- (Unix) a kept file replaced with the same size and modified time is uploaded;
- guard: a kept, untouched file is uploaded once across repeated scans.

Unit tests in `watcher.rs`: deleting and archiving drop the entry; keeping the file keeps it.

## Success criteria

- [x] The two new tests fail before the fix and pass after
- [x] `cargo fmt --check`, strict clippy and the file-manager tests pass
- [x] Independent review, findings handled
- [x] PR CI green
