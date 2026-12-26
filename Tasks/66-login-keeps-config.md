# 66: login keeps the config file

**Status:** done (PR #219). **Type:** `fix:`. **Branch:** `fix/login-keeps-config`

Touches where the sign-in is saved; approved by the user ("Fix login").

## Problem

Every sign-in (`login` for Put.io, the pasted Real-Debrid token, the Real-Debrid device
code) loaded the config, set the token and wrote the whole struct back. In a file that
was already there this dropped comments and keys this version does not know, replaced
`~` paths with expanded ones, and wrote every default out as a setting.

## Change

- `save_sign_in` in `putio-sync-cli/src/commands/login.rs`, used by all three sign-ins.
  For a file that exists it calls the existing `Config::edit_sign_ins` (what a renewed
  Real-Debrid token already uses): the change is applied to what the file holds and only
  `[auth]`, `[provider]` and `[providers.*]` keys that differ are edited.
- That edit keeps the file's mode, and a file written by hand is often readable by
  others, so the file is set to 0600 before the token is written. The old whole-file
  save did this as a side effect.
- A file that does not load is still refused before anything is written. With no file
  yet, a new private one is written from the defaults, as before.
- The sign-in flow itself (what is asked, checked and sent) is unchanged. No new
  dependency, no schema or API change.

## Tests

In `login.rs`: a hand-written config (comment, `~` path with a trailing comment, a
setting from a newer version, mode 0644) keeps all of it through a pasted Real-Debrid
token and through a Put.io token saved as the default and beside another provider, ends
0600, and loads with the new sign-in. A first sign-in writes a new 0600 file.

## Success criteria

- [x] The two hand-written-config tests failed before the change (the comment was lost)
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] Changelog updated
- [x] Independent review, findings handled
- [x] PR CI green

## Known and left

- The Put.io browser sign-in is not run end to end by a test; its save step is.
- Not tried against a real Put.io or Real-Debrid account.
- A config path that is a symlink is now written through to its target and the link
  stays (as the settings save and token renewal already do). Before, the link was
  replaced by a regular file.
- A new config folder is still created with default permissions; the file in it is 0600.

## Review

A security-minded read-only review found nothing blocking: the closures are the old code
moved; there is no moment the token is in a file others can read; no error carries the
token or file content; no lock is taken twice. It asked for tests, now added: an older
username and password, an inline `[auth]`, and a device sign-in are each replaced with
nothing of them left in the file; a device sign-in on a hand-written file with no
`[provider]`.

Checks: the full workspace run was on the commit before those tests: 3,850 passed, 1
failed (`listings_are_reused_until_the_ttl_passes` in the DLNA crate, a cache timing
test; it passes alone). On the final code: format, the CLI crate's strict and lite
lint, and the CLI crate's tests (244 passed).
