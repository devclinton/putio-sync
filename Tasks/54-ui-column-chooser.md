# 54: Choose the columns of the list pages

**Status:** done (#195). **Type:** `feat:`. **Branch:** `feat/ui-column-chooser`

## Problem

The Files, put.io and Transfers tables always show every column. On a narrow window, or
for someone who never reads the Kind or Speed column, that is width taken from the name.

## Change

- `listControls` (`ui/listctl.js`) takes `optional`: the columns a person may hide. It
  returns a **Columns** menu for the toolbar (a tick box per column) and `shows(key)`; a
  sortable heading of a hidden column is left out by `th()`. Name, the tick box and Actions
  can never be hidden.
- The pages leave out the heading and cells of a hidden column: Files (Kind, Size,
  Modified), put.io (Type, Size, Date), Transfers (Status, Progress, Size, Speed).
- `ui/listprefs.js` keeps the hidden columns per list in the browser
  (`putio-sync.columns.<list>`), beside the remembered sort; showing everything forgets it.
- Sorting by a hidden column still works from the Sort menu.
- Nothing reaches the daemon or the config. No new dependency. One new string: "Columns".

## Review

Nothing blocking. Confirmed by the reviewer: in each page a column's heading and cells are
gated by the same key, nothing in these pages addresses cells by position or uses a
colspan, the rename row and the highlights find their cells by class, and the menu is
built once per visit so it stays open across redraws. Fixed: on a phone the panel could
hang off the screen edge, so it now opens in the flow under the button; the menu closes on
Escape or a click outside. Left: a toggle made while a file is being renamed applies when
the rename ends.

## Files touched

- `putio-sync-api/ui/listprefs.js`, `ui/listctl.js`, `ui/pages/{files,putio,transfers}.js`,
  `ui/app.css`, `ui/i18n/en.json`
- `putio-sync-api/tests/ui/listprefs.test.mjs`
- `CHANGELOG.md` (Unreleased/Added)

## Test plan

Node tests for the storage: hidden columns come back per list; showing all forgets; only
columns the list offers are hidden; junk, no storage and throwing storage hide nothing; the
sort and the columns of a list do not touch each other. The menu and the tables build DOM,
so they are checked in a browser.

## Success criteria

- [x] The new tests fail before the change and pass after
- [x] The whole UI node suite passes
- [x] `ui_assets`, `ui_i18n` and `ui_js` tests pass
- [x] Checked in a browser against a local daemon, with a sample table built on the served list control: headings and cells stay in step as columns are hidden and shown, the choice is saved and comes back, sorting by a hidden column works, the menu closes on Escape and on a click outside, a list with nothing to hide shows no menu, and at phone width the panel opens inside the screen (the real list pages need a sign-in and were not opened)
- [x] Independent review, findings handled
- [x] PR CI green
