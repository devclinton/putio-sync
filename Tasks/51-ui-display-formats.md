# 51: Choose the clock, date and file-size formats in the web UI

**Status:** done (#191). **Type:** `feat:`. **Branch:** `feat/ui-display-formats`

## Problem

The web UI shows times in whatever the browser locale decides and sizes in binary units
labelled KB/MB. Someone who wants a 24-hour clock, ISO dates, or sizes that match what their
NAS and `ls -h --si` show has no way to say so.

## Change

- New `ui/display.js`: owns three per-browser choices, saved in localStorage under
  `putio-sync.display` like the appearance setting (`theme.js`): clock `auto|12|24`, date
  `auto|iso`, size `binary|decimal`. Unknown or corrupt stored values fall back to the first
  (today's) value. It works without `window` or storage (node tests). `set()` fires a
  `displaychange` event.
- `format.js` reads it: `bytes()` (and so `speed()`) uses base 1000 and the labels
  B, kB, MB, GB, TB, PB when decimal; `dateTime()` uses `hourCycle` for 12/24-hour and
  `YYYY-MM-DD HH:MM` for the ISO date. With the defaults the output is unchanged.
- Settings, General: a Display card beside Appearance, with the same "Saved in this browser
  only." note.
- A change shows on a page's next render or poll; pages are not re-mounted on a change
  (the language setting behaves the same way).
- One asset line in `putio-sync-api/src/ui.rs`. No API route, config, schema or dependency.
  Five new English strings in `ui/i18n/en.json`, untranslated; catalogs stay above 90%.

## Review

Nothing blocking. The review found displays that formatted on their own and would have
ignored the choice; they now follow it: the bandwidth limit on Status and in Settings, the
log view's time, the Stats chart labels, the storage forecast's day, and the "last sent"
times of notifications and usage statistics (those two now use the UI's usual date and time
format, without seconds). A size that rounds up to a full unit ("1000.0 kB") now moves to
the next unit; this also fixes the same case in 1024 mode. Left: the workbench's memory
figures stay in KiB/MiB; another open tab picks the change up on reload; the Settings
hints that explain config units (MiB) are unchanged because the config's unit is.

## Files touched

- `putio-sync-api/ui/{display,format}.js`, `putio-sync-api/ui/settings/general.js`
- `putio-sync-api/src/ui.rs`, `putio-sync-api/ui/i18n/en.json`
- `putio-sync-api/tests/ui/display.test.mjs`
- `CHANGELOG.md` (Unreleased/Added)

## Test plan

`node --test putio-sync-api/tests/ui/*.test.mjs`: defaults equal the old output; 12 and
24-hour clock; ISO date; decimal sizes at 999, 1000, 1500, 1e6, 1e9; unknown and corrupt
stored values; no `window`. Then the Rust UI asset and i18n tests.

## Success criteria

- [x] The display tests fail before the change and pass after
- [x] The whole UI node suite passes
- [x] `ui_assets`, `ui_i18n` and `ui_js` tests pass
- [x] Checked in a browser against a local daemon: the card renders, a click saves the choice and changes the formatted output (the card was mounted by hand: the daemon had no sign-in, so the Settings page itself was not reached)
- [x] PR CI green
