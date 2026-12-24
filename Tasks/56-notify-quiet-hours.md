# 56: Quiet hours for email notifications

**Status:** in review. **Type:** `feat:`. **Branch:** `feat/notify-quiet-hours`

Adds a config setting and a field to an API answer; the owner approved quiet hours first.

## Problem

Email notifications are sent whenever an event happens. A download that finishes at 3 am
buzzes a phone at 3 am; the only way to stop that was to turn email off.

## Change

- `[notifications.smtp] quiet_hours = "22:00-07:00"`: local time of the machine, may run
  past midnight, empty (the default) for none. Checked on load and on a settings save: two
  different `HH:MM` times, or an error naming the field. Applies at once, like the other email settings.
- During the quiet hours the email service holds what it would send (after grouping). When
  they end, or the setting is removed, what was held goes out as one email: the message
  itself if there was one, else "N notifications from quiet hours" listing up to 50, the
  rest counted. At most 200 are kept; more are counted.
- The test button always sends. With email turned off, what was held is dropped, as a
  queued email is. What was held is in memory: a restart during the quiet hours loses it.
- `GET /settings/notifications`' email status gains `held` (a count). The Settings page has
  a Quiet hours field and shows the count.
- Email only. Hooks run the owner's own commands, and notifier plugins group for
  themselves: neither is held. No schema change, no new dependency.

## Files touched

- `putio-sync-core/src/email.rs`, `putio-sync-notify/src/lib.rs`, `putio-sync-notify/tests/smtp.rs`
- `putio-sync-api/ui/notify.js`, `ui/settings/notifications.js`, `ui/i18n/en.json`,
  `tests/ui/notify.test.mjs`
- `config.example.toml`, `site/book/src/config-reference.md` (generated), `CHANGELOG.md`

## Test plan

- `email.rs`: no quiet hours by default and nothing written; a range over midnight and one
  within a day, with the start quiet and the end not; text that is not two different times
  is refused naming the field and holds nothing.
- `tests/smtp.rs` against the fake mail server with a clock the test moves: two events at
  23:00 send nothing and are counted as held; at 07:00 one summary with both arrives, and a
  daytime event is sent at once; a single held email is sent as it is when the setting is
  removed; the test email is sent at night.
- `notify.test.mjs`: the form field round-trips; the status line counts held email.

## Success criteria

- [x] The Rust tests did not compile before the change and pass after
- [ ] `cargo fmt --check`, strict clippy (full and lite) and the core, notify, API and CLI tests pass
- [ ] Config reference page regenerated and its check passes
- [ ] Independent review, findings handled
- [ ] PR CI green
