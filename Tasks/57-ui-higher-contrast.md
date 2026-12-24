# 57: Higher-contrast choice in the web UI

**Status:** done (#200). **Type:** `feat:`. **Branch:** `feat/ui-higher-contrast`

## Problem

The palettes meet WCAG AA (4.5:1), with soft tinted neutrals and faint borders. On a washed-out
screen, in bright light or for someone with low vision that is not enough, and the UI ignored
the system's increase-contrast setting.

## Change

- The appearance setting (`ui/theme.js`, `putio-sync.appearance`) gains `contrast`: `system`
  (the default: follows `prefers-contrast: more`), `standard` or `more`. More contrast is
  `data-contrast="more"` on `<html>`, before the first paint. The system's wish is read in
  the script, not in a media query, so the stylesheet holds one palette.
- `app.css`: a `[data-contrast="more"]` palette after the accent rules. Neutrals are untinted
  and the same for every accent (black or white text, borders at least 3:1); each accent and
  status colour keeps its hue and moves in lightness until it is 7:1 on every surface. Cards
  get a visible outline and the focus ring is 3px.
- `specs/012-ui-themes/themes.py --contrast` generates and checks the rules.
- Settings, General, Appearance gets a Contrast choice.
- Without a system wish for more contrast the default is the UI as it was. Nothing reaches
  the daemon or the config. No new dependency.

## Review

Nothing blocking. Confirmed by the reviewer: the palette wins the cascade for the page, each
accent and the accent swatches; the derived tokens follow; `index.html` is the only page, so
sign-in and the wizard are covered. Fixed: a chip with a zero count was dimmed to half
opacity (about 2.8:1), the progress bar's track was nearly invisible on a card, the primary
button's gradient took white text under 7:1, and placeholder text was the browser's grey;
Safari before 14 now also follows a system change. Left: badges are text on a tint of
itself, 5.9:1 to 7:1; the logo's glyph on its gradient; chart gridlines are as heavy as the
axis; card outlines are box shadows, which Windows forced colours drops (as before).

## Tests

- `tests/ui/contrast.test.mjs`: default, system wish (also changing while open), More and
  Standard, saved choices, old or unknown saved values, no `matchMedia`, the stylesheet.
- `tests/ui_assets.rs` `higher_contrast_meets_aaa`: text pairs 7:1 and borders 3:1 for the
  page and each accent, in both modes.

## Success criteria

- [x] The new tests failed before the change
- [x] JS tests, `cargo fmt --check`, strict clippy and the API tests pass
- [x] Looked at in a browser, light and dark
- [x] Independent review, findings handled
- [x] PR CI green

## Files touched

`putio-sync-api/ui/theme.js`, `ui/app.css`, `ui/settings/general.js`, `ui/i18n/en.json`,
`tests/ui/contrast.test.mjs`, `tests/ui/density.test.mjs`, `tests/ui/reading.test.mjs`,
`tests/ui_assets.rs`, `specs/012-ui-themes/themes.py`,
`CHANGELOG.md`.
