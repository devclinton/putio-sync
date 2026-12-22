# 40: Doctor warns when the database is on a network share

**Status:** proposed. **Type:** `feat:`. **Branch:** `feat/doctor-network-share`

## Goal

The docs say to keep the database on a local disk because SQLite locking is unreliable on NFS and
SMB shares (`site/book/src/sync-and-watch.md:494`, `guides/docker.md:49`, `guides/windows.md:46`).
Nothing checks it. A NAS user who mounts `config/` from a share gets "database is locked" errors
or a corrupt database, and no hint why.

## Change

- `putio-sync-telemetry/src/gauges.rs`, next to `disk_usage`: `network_filesystem(dir) ->
  io::Result<Option<String>>`, the filesystem name when the folder is on a network share.
  - Linux: `rustix::fs::statfs` `f_type` (NFS, SMB, SMB2, CIFS, 9p, FUSE-sshfs is not detectable
    and stays unknown).
  - macOS: `statfs` `f_fstypename` (`nfs`, `smbfs`, `afpfs`, `webdav`).
  - Windows: `GetDriveTypeW` is `DRIVE_REMOTE`, and UNC paths.
  - Uses the crates the telemetry crate already depends on (rustix, windows-sys). No new dependency.
- `putio-sync-doctor/src/checks/local.rs` `database`: a warning when the database folder is on a
  network share, with a suggestion to move it to a local disk (`[database] path`). Message text
  goes through `msg!` like the others, so `make i18n-cli` may need running.
- CHANGELOG (Unreleased/Added).

## Files touched

- `putio-sync-telemetry/src/gauges.rs`
- `putio-sync-doctor/src/checks/local.rs`
- generated i18n files if the message catalog needs them; `CHANGELOG.md`

## Test plan

- Unit: the filesystem-name classifier maps the known magic numbers / names to "network" and
  local ones (apfs, ext4, xfs, btrfs, ntfs, tmpfs) to local.
- Unit: `network_filesystem` on a temp folder returns `None`.
- Doctor: the `database` check stays `Ok` on a local temp folder. The warning path is tested
  through a small seam (the check takes the detected filesystem name), since CI has no share.

## Success criteria

- [ ] Classifier and doctor tests pass; the local case is unchanged
- [ ] Build, test, clippy and fmt pass for the workspace, and `make ci` passes (Linux, lite CLI)
- [ ] Independent review of the diff against this plan
