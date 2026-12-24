# 52: List pages remember their sort order

**Status:** done (#193). **Type:** `feat:`. **Branch:** `feat/ui-remember-sort`

## Problem

The Files, put.io and Transfers pages sort by a heading or the Sort menu, and keep the
choice only in the address. Leaving the page and coming back through the navigation showed
the default order again, so a person who always wants "newest first" picked it every visit.

## Change

- `ui/listprefs.js` (no DOM): `recall(list, keys)` and `remember(list, sort)` keep one
  sort per list in `localStorage` (`putio-sync.sort.<list>`), like the appearance.
- `listControls` takes the list's `name`. With no `sort` in the address it starts from the
  remembered one; a pick from the menu or a heading is remembered; "Default order" forgets.
- The address still wins, so a shared or bookmarked link shows what it says, and opening
  one does not change what is remembered.
- The filter is deliberately not remembered: one left on from another day would hide files
  with nothing on screen to explain why.
- Nothing reaches the daemon or the config. No new dependency, no new text to translate.

## Files touched

- `putio-sync-api/ui/listprefs.js` (new), `ui/listctl.js`, `ui/pages/{files,putio,transfers}.js`
- `putio-sync-api/src/ui.rs` (asset table)
- `putio-sync-api/tests/ui/listprefs.test.mjs` (new)
- `CHANGELOG.md` (Unreleased/Added)

## Test plan

Node tests for `listprefs.js`: a sort comes back per list; the default order forgets; a
column the list no longer has, or junk in storage, is ignored; no storage or storage that
throws changes nothing. `listControls` builds DOM, so its wiring is checked in a browser.

## Success criteria

- [x] The new tests fail without the module and pass with it
- [x] The whole UI node suite passes
- [x] `ui_assets`, `ui_i18n` and `ui_js` tests pass
- [x] Checked in a browser against a local daemon, driving the served list control: a pick is stored and comes back, a link's sort wins without being stored, a heading click is stored, the default order forgets, a list without a name stores nothing (the real list pages need a sign-in and were not opened)
- [x] Independent review: nothing blocking. Left: a link with an unknown `sort=` falls back to the remembered order, and a link cannot force the default order while a sort is remembered
- [x] PR CI green
