# 55: Text size and motion choices in the web UI

**Status:** done (#197). **Type:** `feat:`. **Branch:** `feat/ui-accessibility-choices`

## Problem

The UI's text is one size, and its entrance animations and transitions follow only the
system's reduce-motion setting. On a TV-sized or high-density screen, or for someone who
finds the motion distracting but shares the machine's settings, there was nothing to change
short of the browser's zoom, which also scales the layout.

## Change

- The appearance setting (`ui/theme.js`, `putio-sync.appearance`) gains `text`: `default`,
  `large` (112.5%) or `larger` (125%), and `motion`: `system` (as before) or `reduced`.
  Both are put on `<html>` before the first paint.
- `app.css`: every font size is already in rem, so the root size scales all text; reduced
  motion stops animations and transitions everywhere.
- Settings, General, Appearance gets Text size and Motion choices.
- Defaults are the UI as it was. Nothing reaches the daemon or the config. No new
  dependency. A higher-contrast choice from the same list item is a separate change: it
  needs its own palettes.

## Review

Nothing blocking. Fixed: the sidebar width and the phone tab bar's height were fixed in px
and would have clipped larger labels, so they now grow with the text (and are unchanged at
the default size); Reduced now also stops the colour fade of a mode or accent change.
Confirmed by the reviewer: nothing else sets the root size, no font size is in px, no
animation is load-bearing and no script waits for one to end. Left: the 600 px and 900 px
layout breakpoints do not move with the text size; the chart's axis labels keep a 16 px
line.

## Files touched

- `putio-sync-api/ui/theme.js`, `ui/app.css`, `ui/settings/general.js`, `ui/i18n/en.json`
- `putio-sync-api/tests/ui/reading.test.mjs` (new), `tests/ui/density.test.mjs`
- `CHANGELOG.md` (Unreleased/Added)

## Test plan

Node tests run `theme.js` in a fake page: defaults put nothing on the page; a choice is
applied and saved; saved choices are applied on load; old or unknown saved values are the
defaults; the choices do not disturb each other; the stylesheet has the three rules. All
six fail before the change. The look is checked in a browser.

## Success criteria

- [x] The new tests fail before the change and pass after
- [x] The whole UI node suite passes
- [x] `ui_assets`, `ui_i18n` and `ui_js` tests pass
- [x] Checked in a browser against a local daemon: the root size goes 16, 18, 20 px and the text follows; buttons and the segmented controls do not clip; Reduced sets every transition to none, including during a mode change; at phone width with Larger nothing overflows sideways and the space kept for the tab bar grows to 75 px. The sidebar and tab bar themselves are hidden without a sign-in and were not seen
- [x] Independent review, findings handled
- [x] PR CI green
