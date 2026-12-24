# 53: Compact rows in the web UI

**Status:** in review. **Type:** `feat:`. **Branch:** `feat/ui-density-columns`

## Problem

Every table row is padded for comfort (12 px), so a long list of files or transfers shows
few rows on a desktop screen. There was no way to tighten it.

## Change

- The appearance setting (`ui/theme.js`, saved in the browser as `putio-sync.appearance`)
  gains `density`: `comfortable` (the default, as before) or `compact`. Like the mode and
  accent it is put on `<html>` (`data-density`) before the first paint.
- `app.css`: compact tightens table cells, the small buttons inside tables and the progress
  bar's margin, on screens wider than 600 px. Phones keep the comfortable rows: there a row
  is a stacked card with touch-sized controls.
- Settings, General, Appearance gets a Density choice between Mode and Accent.
- A choice saved before this existed reads as comfortable. Nothing reaches the daemon or
  the config. No new dependency.
- The column chooser from the same list item is a separate change.

## Files touched

- `putio-sync-api/ui/theme.js`, `ui/app.css`, `ui/settings/general.js`, `ui/i18n/en.json`
- `putio-sync-api/tests/ui/density.test.mjs` (new)
- `CHANGELOG.md` (Unreleased/Added)

## Test plan

Node tests run `theme.js` in a fake page: the default puts nothing on the page; compact is
applied, saved and announced; a saved choice is applied on load; an old or unknown saved
value is comfortable; changing density keeps mode and accent; the stylesheet has the
compact table rule. All six fail before the change. The look is checked in a browser.

## Success criteria

- [x] The density tests fail before the change and pass after
- [x] The whole UI node suite passes
- [ ] `ui_assets`, `ui_i18n` and `ui_js` tests pass
- [ ] Checked in a browser
- [ ] Independent review, findings handled
- [ ] PR CI green
